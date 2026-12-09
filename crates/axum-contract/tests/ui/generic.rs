#[derive(Debug, axum_contract::Problem)]
enum Generic<T> {
    #[problem(type = "x", status = 400, title = "X")]
    X(T),
}
fn main() {}
