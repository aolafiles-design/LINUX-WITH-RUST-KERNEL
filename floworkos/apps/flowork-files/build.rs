fn main() {
    slint_build::compile("ui/main.slint").expect("failed to compile Flowork Files UI");
    slint_build::compile("ui/portal_picker.slint")
        .expect("failed to compile Flowork File Picker UI");
}
