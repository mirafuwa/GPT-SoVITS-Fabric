fn main() {
    if let Err(error) = mirafuwa_app_protocol::mcp::run(
        "com.mirafuwa.gptsovitsfabric",
        if cfg!(windows) {
            "gpt-sovits-fabric.exe"
        } else {
            "gpt-sovits-fabric"
        },
    ) {
        eprintln!("{error}");
        std::process::exit(1);
    }
}
