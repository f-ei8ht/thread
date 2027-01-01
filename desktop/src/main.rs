#![forbid(unsafe_code)]

mod app;
mod auth;
mod boards;
mod controls;
mod theme;
mod workspaces;

fn main() {
    rune::set_app_id("thread-desktop");
    if rune::set_app_icon(include_bytes!("../assets/icons/app/linux/256.png").as_slice()).is_err() {
        eprintln!("Could not load the embedded Thread app icon");
    }
    match thread_desktop::config::Backend::from_env() {
        Ok(Some(backend)) if std::env::var_os("THREAD_READINESS_ONLY").is_none() => {
            auth::app(backend).run();
            return;
        }
        Err(_) => {
            eprintln!(
                "Invalid THREAD_BACKEND_URL: expected an HTTPS origin or HTTP loopback IP origin"
            );
            std::process::exit(2);
        }
        _ => {}
    }
    #[cfg(debug_assertions)]
    match app::development_app() {
        Ok(app) => app.run(),
        Err(_) => {
            eprintln!(
                "Invalid THREAD_BACKEND_URL: expected an HTTPS origin or HTTP loopback IP origin"
            );
            std::process::exit(2);
        }
    }
    #[cfg(not(debug_assertions))]
    rune::run(app::spec());
}
