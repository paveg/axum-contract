use axum_contract::Problem;

#[derive(Debug, thiserror::Error, Problem)]
enum E {
    #[error("x")]
    #[problem(type = "about:blank", status = 404, title = "Not Found")]
    NotFound,
}

fn main() {}
