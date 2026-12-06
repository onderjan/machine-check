//! This module tests the standard examples: their inherent properties and ones
//! mentioned in the example comment, if any.
//!
//! If an example is a normal example but also in book, properties may be tested twice.

use crate::examples::harness::{test_example, TestConfig};

#[test]
fn conditional_panic() {
    // inherent property should NOT hold in conditional panic
    test_example(
        "conditional_panic",
        TestConfig::new_inherent(),
        r#"{"result":{"Ok":"False"},"stats":{"num_refinements":8,"num_generated_states":12,"num_final_states":3,"num_generated_transitions":514,"num_final_transitions":5,"inherent_panic_message":"Example panic 2"}}"#,
    );
}

#[test]
fn counter() {
    test_example(
        "counter",
        TestConfig::new_inherent(),
        r#"{"result":{"Ok":"True"},"stats":{"num_refinements":0,"num_generated_states":10,"num_final_states":9,"num_generated_transitions":10,"num_final_transitions":10,"inherent_panic_message":null}}"#,
    );
    // no properties specified within the example itself
}

#[test]
fn division() {
    // inherent property should NOT hold in division due to the possibility of division by zero
    test_example(
        "division",
        TestConfig::new_inherent(),
        r#"{"result":{"Ok":"False"},"stats":{"num_refinements":8,"num_generated_states":20,"num_final_states":11,"num_generated_transitions":522,"num_final_transitions":21,"inherent_panic_message":"attempt to divide by zero"}}"#,
    );
}

#[test]
fn exclusive_or() {
    // the property should hold, but it takes a long time without the equality domain
    test_example(
        "exclusive_or",
        TestConfig::new_property("AG![xor_value.as_u64() == 0]").with_release(),
        r#"{"result":{"Ok":"True"},"stats":{"num_refinements":384,"num_generated_states":687,"num_final_states":64,"num_generated_transitions":8367,"num_final_transitions":4097,"inherent_panic_message":null}}"#,
    );
}

#[test]
fn hierarchy() {
    // the property should be dependent if the wrong div is not enabled
    test_example(
        "hierarchy",
        TestConfig::new_property("AG![specified_value == impl_value]"),
        r#"{"result":{"Ok":"Dependent"},"stats":{"num_refinements":9,"num_generated_states":44,"num_final_states":17,"num_generated_transitions":1057,"num_final_transitions":34,"inherent_panic_message":null}}"#,
    );
    // the property should not hold if the wrong div is enabled
    test_example(
        "hierarchy",
        TestConfig::new_property("AG![specified_value == impl_value]")
            .with_arg("--system-wrong-div-by-zero"),
        r#"{"result":{"Ok":"False"},"stats":{"num_refinements":5,"num_generated_states":14,"num_final_states":6,"num_generated_transitions":71,"num_final_transitions":12,"inherent_panic_message":null}}"#,
    );
}

#[test]
fn mu_even() {
    // inherent property should hold
    test_example(
        "mu_even",
        TestConfig::new_inherent(),
        r#"{"result":{"Ok":"True"},"stats":{"num_refinements":0,"num_generated_states":3,"num_final_states":2,"num_generated_transitions":3,"num_final_transitions":3,"inherent_panic_message":null}}"#,
    );

    // example property given
    test_example(
        "mu_even",
        TestConfig::new_property("gfp![X, value.as_u64() == 0 && AX![AX![X]]]"),
        r#"{"result":{"Ok":"True"},"stats":{"num_refinements":0,"num_generated_states":3,"num_final_states":2,"num_generated_transitions":3,"num_final_transitions":3,"inherent_panic_message":null}}"#,
    );
}

#[test]
fn mu_infinitely_often() {
    // inherent property should hold
    test_example(
        "mu_infinitely_often",
        TestConfig::new_inherent(),
        r#"{"result":{"Ok":"True"},"stats":{"num_refinements":1,"num_generated_states":8,"num_final_states":3,"num_generated_transitions":9,"num_final_transitions":5,"inherent_panic_message":null}}"#,
    );

    // example properties given, these are also in the book

    // whether p == 1 holds eventually forever (should not hold)
    test_example(
        "mu_infinitely_often",
        TestConfig::new_property("AF![AG![p.as_u64() == 1]]"),
        r#"{"result":{"Ok":"False"},"stats":{"num_refinements":1,"num_generated_states":8,"num_final_states":3,"num_generated_transitions":9,"num_final_transitions":5,"inherent_panic_message":null}}"#,
    );

    // whether p == 1 holds infinitely often for all paths (AFG[p == 1])
    // This should be the correct translation as per Cranen, Groote & Reniers,
    // "A linear translation from LTL to the first-order modal μ-calculus" page 6.
    test_example(
        "mu_infinitely_often",
        TestConfig::new_property("lfp![X,gfp![Y, AX![X] || (p.as_u64() == 1 && AX![Y])]]"),
        r#"{"result":{"Ok":"True"},"stats":{"num_refinements":1,"num_generated_states":8,"num_final_states":3,"num_generated_transitions":9,"num_final_transitions":5,"inherent_panic_message":null}}"#,
    );

    // Not used from 0.6.1 onward, but previously used in version 0.6.0
    // whether p == 1 holds infinitely often for at least one path
    // this does not give us the demonstration of difference between AFAG and AFG
    test_example(
        "mu_infinitely_often",
        TestConfig::new_property("gfp![Y, lfp![X, (p.as_u64() == 1 && EX![Y]) || EX![X]]]"),
        r#"{"result":{"Ok":"True"},"stats":{"num_refinements":1,"num_generated_states":8,"num_final_states":3,"num_generated_transitions":9,"num_final_transitions":5,"inherent_panic_message":null}}"#,
    );
}

#[test]
fn parametric() {
    // inherent property should hold
    test_example(
        "parametric",
        TestConfig::new_inherent(),
        r#"{"result":{"Ok":"True"},"stats":{"num_refinements":0,"num_generated_states":3,"num_final_states":2,"num_generated_transitions":3,"num_final_transitions":3,"inherent_panic_message":null}}"#,
    );

    // example properties given

    test_example(
        "parametric",
        TestConfig::new_property("AG![value.as_u64() == 0]"),
        r#"{"result":{"Ok":"Dependent"},"stats":{"num_refinements":5,"num_generated_states":69,"num_final_states":33,"num_generated_transitions":96,"num_final_transitions":50,"inherent_panic_message":null}}"#,
    );
    test_example(
        "parametric",
        TestConfig::new_property("AG![value.as_u64() == 1]"),
        r#"{"result":{"Ok":"False"},"stats":{"num_refinements":0,"num_generated_states":3,"num_final_states":2,"num_generated_transitions":3,"num_final_transitions":3,"inherent_panic_message":null}}"#,
    );
    test_example(
        "parametric",
        TestConfig::new_property("EF![value.as_u64() > 15]"),
        r#"{"result":{"Ok":"False"},"stats":{"num_refinements":0,"num_generated_states":3,"num_final_states":2,"num_generated_transitions":3,"num_final_transitions":3,"inherent_panic_message":null}}"#,
    );
    test_example(
        "parametric",
        TestConfig::new_property("EF![value.as_u64() > 8]"),
        r#"{"result":{"Ok":"Dependent"},"stats":{"num_refinements":30,"num_generated_states":115,"num_final_states":44,"num_generated_transitions":172,"num_final_transitions":88,"inherent_panic_message":null}}"#,
    );
    test_example(
        "parametric",
        TestConfig::new_property("EF![value.as_u64() >= 0]"),
        r#"{"result":{"Ok":"True"},"stats":{"num_refinements":0,"num_generated_states":3,"num_final_states":2,"num_generated_transitions":3,"num_final_transitions":3,"inherent_panic_message":null}}"#,
    );
    test_example(
        "parametric",
        TestConfig::new_property("AF![value.as_u64() > 0]"),
        r#"{"result":{"Ok":"False"},"stats":{"num_refinements":64,"num_generated_states":368,"num_final_states":151,"num_generated_transitions":784,"num_final_transitions":287,"inherent_panic_message":null}}"#,
    );
    test_example(
        "parametric",
        TestConfig::new_property("EX![AF![value.as_u64() > 8]]"),
        r#"{"result":{"Ok":"Dependent"},"stats":{"num_refinements":31,"num_generated_states":116,"num_final_states":44,"num_generated_transitions":174,"num_final_transitions":88,"inherent_panic_message":null}}"#,
    );
    test_example(
        "parametric",
        TestConfig::new_property("AF![value.as_u64() > 0]"),
        r#"{"result":{"Ok":"False"},"stats":{"num_refinements":64,"num_generated_states":368,"num_final_states":151,"num_generated_transitions":784,"num_final_transitions":287,"inherent_panic_message":null}}"#,
    );
    test_example(
        "parametric",
        TestConfig::new_property("EU![value.as_u64() == 0, value.as_u64() >= 5]"),
        r#"{"result":{"Ok":"Dependent"},"stats":{"num_refinements":21,"num_generated_states":109,"num_final_states":43,"num_generated_transitions":240,"num_final_transitions":70,"inherent_panic_message":null}}"#,
    );
    test_example(
        "parametric",
        TestConfig::new_property("AU![value.as_u64() == 0, value.as_u64() >= 5]"),
        r#"{"result":{"Ok":"False"},"stats":{"num_refinements":41,"num_generated_states":229,"num_final_states":107,"num_generated_transitions":380,"num_final_transitions":184,"inherent_panic_message":null}}"#,
    );
}

#[test]
fn recovery() {
    // first, test with disabled reset input

    // inherent property should hold
    test_example(
        "recovery",
        TestConfig::new_inherent().with_release(),
        r#"Reset input is disabled
{"result":{"Ok":"True"},"stats":{"num_refinements":0,"num_generated_states":18,"num_final_states":17,"num_generated_transitions":18,"num_final_transitions":18,"inherent_panic_message":null}}"#,
    );

    // recovery should not hold
    test_example(
        "recovery",
        TestConfig::new_property("AG![EF![max_value.as_u64() == 0]]").with_release(),
        r#"Reset input is disabled
{"result":{"Ok":"False"},"stats":{"num_refinements":5,"num_generated_states":100,"num_final_states":64,"num_generated_transitions":157,"num_final_transitions":96,"inherent_panic_message":null}}"#,
    );

    // then, test with enabled reset input

    // inherent property should hold
    test_example(
        "recovery",
        TestConfig::new_inherent()
            .with_arg("--system-enable-reset")
            .with_release(),
        r#"Reset input is enabled
{"result":{"Ok":"True"},"stats":{"num_refinements":0,"num_generated_states":18,"num_final_states":17,"num_generated_transitions":18,"num_final_transitions":18,"inherent_panic_message":null}}"#,
    );

    // recovery should hold
    test_example(
        "recovery",
        TestConfig::new_property("AG![EF![max_value.as_u64() == 0]]")
            .with_arg("--system-enable-reset")
            .with_release(),
        r#"Reset input is enabled
{"result":{"Ok":"True"},"stats":{"num_refinements":2998,"num_generated_states":4397,"num_final_states":513,"num_generated_transitions":64053,"num_final_transitions":8977,"inherent_panic_message":null}}"#,
    );
}

#[test]
fn simple_risc() {
    // inherent property should hold
    test_example(
        "simple_risc",
        TestConfig::new_inherent(),
        r#"{"result":{"Ok":"True"},"stats":{"num_refinements":0,"num_generated_states":12,"num_final_states":11,"num_generated_transitions":12,"num_final_transitions":12,"inherent_panic_message":null}}"#,
    );

    // example properties given that should hold
    test_example(
        "simple_risc",
        TestConfig::new_property("AF![reg[1].as_u64() == 1 && pc.as_u64() < 3]"),
        r#"{"result":{"Ok":"True"},"stats":{"num_refinements":0,"num_generated_states":12,"num_final_states":11,"num_generated_transitions":12,"num_final_transitions":12,"inherent_panic_message":null}}"#,
    );

    test_example(
        "simple_risc",
        TestConfig::new_property("AF![reg[1].as_u64() == 1 && pc.as_u64() < 3]").with_release(),
        r#"{"result":{"Ok":"True"},"stats":{"num_refinements":0,"num_generated_states":12,"num_final_states":11,"num_generated_transitions":12,"num_final_transitions":12,"inherent_panic_message":null}}"#,
    );

    test_example(
        "simple_risc",
        TestConfig::new_property("AG![pc.as_u64() <= 9]")
            .with_arg("--strategy")
            .with_arg("decay")
            .with_release(),
        r#"{"result":{"Ok":"True"},"stats":{"num_refinements":272,"num_generated_states":520,"num_final_states":11,"num_generated_transitions":540,"num_final_transitions":13,"inherent_panic_message":null}}"#,
    );
}

#[test]
fn timed_panic() {
    // inherent property should NOT hold in timed panic
    test_example(
        "timed_panic",
        TestConfig::new_inherent(),
        r#"{"result":{"Ok":"False"},"stats":{"num_refinements":2,"num_generated_states":61,"num_final_states":42,"num_generated_transitions":65,"num_final_transitions":46,"inherent_panic_message":"Value must not be 3"}}"#,
    );
}
