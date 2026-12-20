fn main() -> Result<(), String> {
    irontomb_mcp_local::local::serve_stdio(irontomb_mcp_local::local::open_store()?)
}
