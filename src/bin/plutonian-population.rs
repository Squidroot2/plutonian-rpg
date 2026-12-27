fn main() -> std::process::ExitCode {
    plutonian_rpg::population_cli(std::env::args().skip(1))
}
