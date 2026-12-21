fn main() {
    let subscriber = tracing_subscriber::fmt();
    if let Ok(filter) = tracing_subscriber::EnvFilter::try_from_default_env() {
        subscriber.with_env_filter(filter).init();
    } else {
        subscriber.init();
    }

    anvil::winit::run_winit();
}
