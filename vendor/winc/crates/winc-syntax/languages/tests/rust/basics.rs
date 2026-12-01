/// Doc comment with `code`.
#[derive(Debug, Clone)]
pub struct Point<'a> { name: &'a str, x: f64 }

fn main() {
    let s: &'static str = "x";
    let raw = r#"a "quoted" \n raw"#;
    let s = "tab\there \u{1F600} end";
    let c = '❯';
    println!("{}", Point { name: "p", x: 1.5e3 }.x);
    /* outer /* nested */ still comment */
    let n = 0xFF_u8 + 1_000;
}
