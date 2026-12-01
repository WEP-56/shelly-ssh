//! `cargo xtask syntax`：编译 `crates/winc-syntax/languages/` 中的语言定义。
//!
//! 写出 `src/dfa/rules.bin`（规则数据）与 `src/lang/generated.rs`（各语言的文件类型与编辑元数据）。
//! `--check` 只检查定义能否编译、生成的文件是否最新；`--bless` 之后重写各语言的高亮快照。

mod compile;
mod parse;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;

use parse::{Def, Item};

/// 规则数据（`rules.bin`）的字节数上限：数据编进可执行文件，超出时由定义改用稀疏表或简化规则。
const MAX_BLOB_BYTES: usize = 800 * 1024;

/// 语言定义所在的目录。
pub fn languages_dir() -> PathBuf {
    crate::root().join("crates/winc-syntax/languages")
}

/// 定义与共用片段。
type Loaded = (Vec<Def>, HashMap<String, Vec<Item>>);

/// 读取全部定义并处理继承，按 id 排序。
pub fn load(dir: &Path) -> Result<Loaded, String> {
    let mut shared = HashMap::new();
    let mut defs = Vec::new();
    let shared_dir = dir.join("shared");
    for entry in read_dir(&shared_dir)? {
        let def = parse::parse(&entry)?;
        shared.extend(def.fragments);
    }
    for entry in read_dir(dir)? {
        defs.push(parse::parse(&entry)?);
    }
    defs.sort_by(|a, b| a.id.cmp(&b.id));
    let by_id: HashMap<String, Def> = defs.iter().map(|d| (d.id.clone(), d.clone())).collect();
    let defs = defs
        .iter()
        .map(|d| resolve(d, &by_id, 0))
        .collect::<Result<Vec<_>, _>>()?;
    Ok((defs, shared))
}

/// 列出目录中的 `.syntax` 文件，按名字排序。
fn read_dir(dir: &Path) -> Result<Vec<PathBuf>, String> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .map_err(|e| format!("{}: {e}", dir.display()))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|e| e == "syntax"))
        .collect();
    files.sort();
    Ok(files)
}

/// 处理 `extends`：先取父语言的全部内容，再加上本语言的。
///
/// 同名模式中本语言的规则排在父语言的之前，带 `replace` 的模式整体替换父语言的；关键字组与
/// 角色规则追加，片段可以覆盖。
fn resolve(def: &Def, all: &HashMap<String, Def>, depth: usize) -> Result<Def, String> {
    let Some(parent) = &def.extends else {
        return Ok(def.clone());
    };
    if depth > 4 {
        return Err(format!(
            "{}: `extends` nests too deeply",
            def.file.display()
        ));
    }
    let parent = all.get(parent).ok_or_else(|| {
        format!(
            "{}: unknown language `{parent}` in `extends`",
            def.file.display()
        )
    })?;
    let mut out = resolve(parent, all, depth + 1)?;
    out.file = def.file.clone();
    out.id = def.id.clone();
    out.extends = None;
    if !def.name.is_empty() {
        out.name = def.name.clone();
    }
    out.extensions = def.extensions.clone();
    out.files = def.files.clone();
    out.prefixes = def.prefixes.clone();
    out.interpreters = def.interpreters.clone();
    out.dense = def.dense;
    if def.first_line.is_some() {
        out.first_line = def.first_line.clone();
    }
    inherit_metadata(&mut out, def);
    for (kind, _, replace) in &def.keywords {
        if *replace {
            out.keywords.retain(|(k, ..)| k != kind);
        }
    }
    out.keywords.extend(def.keywords.iter().cloned());
    let mut roles = def.roles.clone();
    roles.extend(out.roles);
    out.roles = roles;
    out.fragments.extend(def.fragments.clone());
    for mode in &def.modes {
        match out.modes.iter_mut().find(|m| m.name == mode.name) {
            // `replace`：整体替换父语言的同名模式（例如去掉父语言起始模式中的规则）。
            Some(m) if mode.options.iter().any(|o| o == "replace") => *m = mode.clone(),
            Some(m) => {
                let mut items = mode.items.clone();
                items.append(&mut m.items);
                m.items = items;
                if !mode.options.is_empty() {
                    m.options = mode.options.clone();
                }
            }
            None => out.modes.push(mode.clone()),
        }
    }
    Ok(out)
}

/// 本语言写出的注释符与编辑元数据替换继承来的，没有写出的沿用父语言的。
fn inherit_metadata(out: &mut Def, def: &Def) {
    out.ignore_case |= def.ignore_case;
    if !def.line_comments.is_empty() {
        out.line_comments = def.line_comments.clone();
    }
    if !def.block_comments.is_empty() {
        out.block_comments = def.block_comments.clone();
        out.nested_comments = def.nested_comments;
    }
    let (to, from) = (&mut out.editing, &def.editing);
    for (to, from) in [
        (&mut to.name_chars, &from.name_chars),
        (&mut to.name_sigils, &from.name_sigils),
        (&mut to.name_suffixes, &from.name_suffixes),
        (&mut to.surround, &from.surround),
    ] {
        if !from.is_empty() {
            to.clone_from(from);
        }
    }
    for (to, from) in [
        (&mut to.indent_after, &from.indent_after),
        (&mut to.indent_unit, &from.indent_unit),
        (&mut to.long_bracket_comments, &from.long_bracket_comments),
    ] {
        if from.is_some() {
            to.clone_from(from);
        }
    }
    to.tag_indent |= from.tag_indent;
    if !from.flags.is_empty() {
        to.flags.clone_from(&from.flags);
    }
}

/// 生成 `generated.rs`：每种语言的元数据，以及按 `order.txt` 排列的语言列表。
fn generated(defs: &[Def], order: &[String]) -> Result<String, String> {
    let mut s = String::from(
        "//! 由 `cargo xtask syntax` 根据 `languages/` 中的定义生成，不要手动修改。\n\n\
         use super::Language;\n",
    );
    let constant = |id: &str| id.to_ascii_uppercase().replace('-', "_");
    let strs = |v: &[String]| {
        let items: Vec<String> = v.iter().map(|x| format!("{x:?}")).collect();
        format!("&[{}]", items.join(", "))
    };
    let chars = |v: &str| {
        let items: Vec<String> = v.chars().map(|c| format!("{c:?}")).collect();
        format!("&[{}]", items.join(", "))
    };
    for (i, d) in defs.iter().enumerate() {
        let e = &d.editing;
        let flag = |f: &str| e.flags.iter().any(|x| x == f).to_string();
        let blocks: Vec<String> = (d.block_comments.iter())
            .map(|(a, b)| format!("({a:?}, {b:?})"))
            .collect();
        let fields = [
            ("id", format!("{:?}", d.id)),
            ("name", format!("{:?}", d.name)),
            ("extensions", strs(&d.extensions)),
            ("file_names", strs(&d.files)),
            ("name_prefixes", strs(&d.prefixes)),
            ("interpreters", strs(&d.interpreters)),
            ("compiled", format!("Some({i})")),
            ("ignore_case", d.ignore_case.to_string()),
            ("line_comments", strs(&d.line_comments)),
            ("block_comments", format!("&[{}]", blocks.join(", "))),
            ("nested_comments", d.nested_comments.to_string()),
            ("single_quote_string", flag("single-quotes")),
            ("backtick_string", flag("backticks")),
            ("triple_quotes", flag("triple-quotes")),
            ("long_brackets", format!("{:?}", e.long_bracket_comments)),
            ("cjk_pairs", flag("cjk-pairs")),
            ("names_in_strings", flag("names-in-strings")),
            ("surround", chars(&e.surround)),
            ("name_chars", chars(&e.name_chars)),
            ("name_sigils", chars(&e.name_sigils)),
            ("name_suffixes", chars(&e.name_suffixes)),
            (
                "indent_after",
                chars(e.indent_after.as_deref().unwrap_or("")),
            ),
            ("tag_indent", e.tag_indent.to_string()),
            (
                "indent_unit",
                format!("{:?}", e.indent_unit.as_deref().unwrap_or("    ")),
            ),
            ("first_line", d.first_line.is_some().to_string()),
        ];
        s.push_str(&format!(
            "\n/// `{}` 的元数据。\npub(super) static {}: Language = Language {{\n",
            d.id,
            constant(&d.id)
        ));
        // 与默认值相同的字段不写出。
        let defaults = ["&[]", "false", "None", "\"    \""];
        for (field, value) in fields {
            if !defaults.contains(&value.as_str()) {
                s.push_str(&format!("    {field}: {value},\n"));
            }
        }
        s.push_str("    ..super::DEFAULT\n};\n");
    }
    // 先按 `order.txt` 排列，未列出的语言按 id 排在之后。
    let mut ids: Vec<&str> = Vec::new();
    for id in order {
        if !defs.iter().any(|d| d.id == *id) {
            return Err(format!("order.txt: unknown language `{id}`"));
        }
        ids.push(id);
    }
    ids.extend(
        defs.iter()
            .map(|d| d.id.as_str())
            .filter(|id| !order.iter().any(|o| o == id)),
    );
    let all: Vec<String> = ids.iter().map(|id| format!("&{}", constant(id))).collect();
    s.push_str("\n/// 全部语言（不含纯文本），顺序决定识别时的先后与列表中的顺序。\n");
    s.push_str(&format!(
        "pub(super) static LANGUAGES: &[&Language] = &[{}];\n",
        all.join(", ")
    ));
    Ok(s)
}

/// 读取 `order.txt`：每行一个语言 id，`#` 开始注释。
fn order(dir: &Path) -> Result<Vec<String>, String> {
    let path = dir.join("order.txt");
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(text
        .lines()
        .map(|l| l.split('#').next().unwrap_or("").trim())
        .filter(|l| !l.is_empty())
        .map(str::to_owned)
        .collect())
}

/// 用 rustfmt 排版生成的代码，使其与 `cargo fmt` 的结果一致；rustfmt 不可用时原样返回。
fn rustfmt(code: String) -> String {
    use std::io::Write;
    let child = Command::new("rustfmt")
        .args(["--edition", "2024", "--emit", "stdout"])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn();
    let Ok(mut child) = child else {
        return code;
    };
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(code.as_bytes());
    }
    match child.wait_with_output() {
        Ok(out) if out.status.success() => String::from_utf8(out.stdout).unwrap_or(code),
        _ => code,
    }
}

/// 执行 `cargo xtask syntax [--check] [--bless] [--report]`。
pub fn run(args: &[String]) -> Result<bool, String> {
    let check = args.iter().any(|a| a == "--check");
    let bless = args.iter().any(|a| a == "--bless");
    let report = args.iter().any(|a| a == "--report");
    let dir = languages_dir();
    let (defs, shared) = load(&dir)?;
    let (blob, stats) = compile::compile(&defs, &shared)?;
    if blob.len() > MAX_BLOB_BYTES {
        return Err(format!(
            "规则数据有 {} 字节，超过 {MAX_BLOB_BYTES} 字节；改用稀疏表或简化规则（见 `--report`）",
            blob.len()
        ));
    }
    let code = rustfmt(generated(&defs, &order(&dir)?)?);
    let crate_dir = dir.parent().unwrap_or(&dir).to_owned();
    let blob_path = crate_dir.join("src/dfa/rules.bin");
    let code_path = crate_dir.join("src/lang/generated.rs");
    if report {
        let total: usize = stats.iter().map(|s| s.total_bytes).sum();
        for s in &stats {
            let (id, modes, rules, words) = (&s.id, s.modes, s.rules, s.keywords);
            print!("{id:<12} modes {modes:>2}  rules {rules:>3}  keywords {words:>3}  ");
            let (dfa, dense, sparse, total) =
                (s.dfa_bytes, s.dense_bytes, s.sparse_bytes, s.total_bytes);
            println!("dfa {dfa:>6} B (dense {dense:>6}, sparse {sparse:>6})  added {total:>6} B");
        }
        println!(
            "all {} languages: {} B (file {} B)",
            stats.len(),
            total,
            blob.len()
        );
    }
    if check {
        let current = std::fs::read(&blob_path).unwrap_or_default() == blob
            && std::fs::read_to_string(&code_path).unwrap_or_default() == code;
        if !current {
            return Err("生成的规则不是最新的，请运行 `cargo xtask syntax`".to_owned());
        }
        return Ok(true);
    }
    std::fs::write(&blob_path, &blob).map_err(|e| e.to_string())?;
    std::fs::write(&code_path, &code).map_err(|e| e.to_string())?;
    println!(
        "{}（{} 种语言，{} 字节）",
        blob_path.display(),
        defs.len(),
        blob.len()
    );
    if bless {
        let status = Command::new(env!("CARGO"))
            .args(["test", "-p", "winc-syntax", "--lib", "dfa::tests"])
            .env("WINC_SYNTAX_BLESS", "1")
            .status()
            .map_err(|e| e.to_string())?;
        return Ok(status.success());
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::path::Path;

    /// 编译一段定义，返回出错信息。
    fn error(text: &str) -> String {
        let def = super::parse::parse_text(Path::new("t.syntax"), text).unwrap();
        super::compile::compile(&[def], &HashMap::new()).unwrap_err()
    }

    #[test]
    fn base_modes_must_not_form_a_cycle() {
        let text = "language t\nmode a base b\n  /x/ text\nmode b base a\n  /y/ text\n";
        assert!(error(text).contains("cycle"), "{}", error(text));
    }

    #[test]
    fn rejected_regexes_name_the_line_and_the_reason() {
        let e = error("language t\nmode a\n  /x(?=y)/ text\n");
        assert!(
            e.starts_with("t.syntax:3:") && e.contains("look-around"),
            "{e}"
        );
        let e = error("language t\nmode a\n  /x*/ text\n");
        assert!(e.starts_with("t.syntax:3:") && e.contains("empty"), "{e}");
    }

    /// 全部定义能够编译，且仓库中生成的文件是最新的。
    #[test]
    fn definitions_compile_and_generated_files_are_current() {
        assert_eq!(super::run(&["--check".to_owned()]), Ok(true));
    }
}
