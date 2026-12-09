#[derive(axum_contract::Problem)]
enum NoType {
    #[problem(status = 400, title = "X")]
    X,
}
#[derive(axum_contract::Problem)]
enum NoTitle {
    #[problem(type = "x", status = 400)]
    X,
}
#[derive(axum_contract::Problem)]
enum NoStatus {
    #[problem(type = "x", title = "X")]
    X,
}
fn main() {}
