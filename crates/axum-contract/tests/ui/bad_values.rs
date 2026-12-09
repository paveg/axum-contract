#[derive(axum_contract::Problem)]
enum EmptyType {
    #[problem(type = "", status = 400, title = "X")]
    X,
}
#[derive(axum_contract::Problem)]
enum LowStatus {
    #[problem(type = "x", status = 399, title = "X")]
    X,
}
#[derive(axum_contract::Problem)]
enum HighStatus {
    #[problem(type = "x", status = 600, title = "X")]
    X,
}
#[derive(axum_contract::Problem)]
enum UnknownKey {
    #[problem(type = "x", status = 400, title = "X", color = "red")]
    X,
}
#[derive(axum_contract::Problem)]
enum UnknownFieldKey {
    #[problem(type = "x", status = 400, title = "X")]
    X {
        #[problem(rename = "y")]
        x: u8,
    },
}
fn main() {}
