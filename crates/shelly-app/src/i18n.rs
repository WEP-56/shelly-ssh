//! CPUI Fluent 国际化词条安装与校验辅助函数。

use cpui::i18n::Translations;
use cpui::t;
use shelly_domain::AppLanguage;

/// 构造内置中英文 Fluent 语言包（可供单元测试调用 `.check()` 做静态完整性校验）。
pub fn build_translations() -> Translations {
    Translations::new()
        .add("zh-CN", include_str!("locales/zh-CN.ftl"))
        .add("en-US", include_str!("locales/en-US.ftl"))
}

/// 安装内置中英文 Fluent 语言包并切换到目标语言。
pub fn install_translations(initial: AppLanguage) {
    build_translations().install();
    let _ = cpui::i18n::set_language(initial.tag());
}

/// 翻译预设主机分组名，自定义分组名原样返回。
pub fn translate_group(group: &str) -> String {
    match group {
        "Production" => t!("group-Production").to_string(),
        "Lab" => t!("group-Lab").to_string(),
        "Quick" => t!("group-Quick").to_string(),
        "General" => t!("group-General").to_string(),
        other => other.to_string(),
    }
}

/// 翻译预设命令片段名，自定义片段名原样返回。
pub fn translate_snippet(id: &str, fallback: &str) -> String {
    match id {
        "s-1" => t!("snippet-s-1").to_string(),
        "s-2" => t!("snippet-s-2").to_string(),
        "s-3" => t!("snippet-s-3").to_string(),
        "s-4" => t!("snippet-s-4").to_string(),
        "s-5" => t!("snippet-s-5").to_string(),
        _ => fallback.to_string(),
    }
}
