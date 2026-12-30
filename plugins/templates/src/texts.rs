viiiv_plugin::texts! {
    ["en", "ja"];

    pub(crate) fn apply() = ["Use in this script", "この台本に適用"];
    pub(crate) fn delete() = ["Delete", "削除"];
    pub(crate) fn cancel() = ["Cancel", "キャンセル"];
    pub(crate) fn none() = ["No templates yet", "テンプレートはまだありません"];
    pub(crate) fn defaults(name: &str) = [
        format!("{name} (Default)"),
        format!("{name}（初期設定）"),
    ];
    pub(crate) fn save() = ["Save as template", "テンプレートとして保存"];
    pub(crate) fn name() = ["Template name", "テンプレート名"];
    pub(crate) fn gone() = ["This template is gone", "このテンプレートはもうありません"];
    pub(crate) fn choose_again() = [
        "Choose the template to delete again",
        "削除するテンプレートをもう一度選んでください",
    ];
    pub(crate) fn name_too_long(max: usize) = [
        format!("A name has at most {max} characters"),
        format!("名前は {max} 文字以内にしてください"),
    ];
    pub(crate) fn too_many(max: usize) = [
        format!("No more than {max} templates"),
        format!("テンプレートは {max} 個までです"),
    ];
}
