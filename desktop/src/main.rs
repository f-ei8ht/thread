#![forbid(unsafe_code)]

mod app;
mod auth;
mod boards;
mod controls;
mod theme;
mod workspaces;

fn main() {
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
