//! The base is fixed by the first resolved `type` (CT*). Its own process, so nothing else sets
//! the base first.

use axum_contract::{problem_type_uri, set_problem_base};

#[test]
fn ct3_the_first_resolution_fixes_the_base() {
    assert_eq!(problem_type_uri("email-taken"), "email-taken");

    let error = set_problem_base("https://api.example.com/problems/").unwrap_err();
    assert!(error.contains("already fixed"), "{error}");
    assert_eq!(problem_type_uri("email-taken"), "email-taken");
}

#[test]
fn ct4_a_contract_and_the_responses_agree_whatever_the_order_of_set_problem_base() {
    #[derive(Debug, thiserror::Error, axum_contract::Problem)]
    enum E {
        #[error("taken")]
        #[problem(type = "email-taken", status = 409, title = "Taken")]
        Taken,
    }
    async fn handler() -> Result<(), E> {
        Err(E::Taken)
    }

    let (_, contract) = axum_contract::ContractRouter::<()>::new()
        .route("/x", axum_contract::routing::get(handler))
        .split()
        .unwrap();
    // Too late: the contract above already used the (absent) base.
    assert!(set_problem_base("https://api.example.com/problems/").is_err());
    let runtime = axum_contract::IntoProblem::into_problem(E::Taken).to_response_body();
    assert_eq!(contract.problems[0].type_uri, runtime["type"]);
}
