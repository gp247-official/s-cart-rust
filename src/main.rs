use std::process::ExitCode;

// mimalloc handles a server's many small, short-lived allocations across threads faster than the system allocator...
#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

fn main() -> ExitCode {
    // WHY first: a process started for installed templates must not read the settings or reach the database.
    if let Some(code) = gp247_front::frontend_template_dev::run_sandbox_process() {
        return code;
    }
    app::configure().run()
}
