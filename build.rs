fn main() {
    println!("cargo:rerun-if-changed=ui/");
    println!("cargo:rerun-if-changed=assets/");

    let config = slint_build::CompilerConfiguration::new().with_style("fluent-dark".into());

    slint_build::compile_with_config("ui/app-window.slint", config)
        .expect("Failed to compile ui/app-window.slint with slint-build =1.19.1");
}
