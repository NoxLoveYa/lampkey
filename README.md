# led-setter

Lightweight RGB lighting control for keyboards, written in Rust. Native UI (no webview), tray resident, starts with the system, minimal RAM/CPU.

First backend: Wooting RGB SDK. Other vendors plug in through SDK providers that the app detects and installs on demand.

Status: planning. See [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md).

## License

Licensed under either of [Apache License 2.0](LICENSE-APACHE) or [MIT](LICENSE-MIT) at your option. The embedded font Hanken Grotesk is under the [SIL Open Font License 1.1](crates/gui/ui/fonts/OFL.txt).
