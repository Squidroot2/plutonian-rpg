fn main() -> std::process::ExitCode {
    plutonian_rpg::navmesh_cli(std::env::args().skip(1))
}
