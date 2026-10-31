use evocc_common::{Arena, FileId};
use evocc_evoir::{render_module, Module};
use evocc_lex::Lexer;
use evocc_lower::{
    lower_unit_with_cutpoints, lower_unit_with_locations, lower_unit_with_optimization, Cutpoint,
    ParameterKey,
};
use evocc_parser::Parser;
use evocc_types::TargetDataLayout;

/// Lower `source` once with the cutpoints and once without. The result is the
/// module and the cutpoints of `function`.
fn lower(source: &str, function: &str) -> (Module, Vec<Cutpoint>) {
    let arena = Arena::default();
    let file = FileId::new(1);
    let mut lexer = Lexer::new(file, source);
    let tokens = std::iter::from_fn(|| lexer.next()).collect();
    let mut parser = Parser::new(tokens, file, source);
    let unit = parser.parse_translation_unit_in(&arena);
    assert!(!parser.had_error(), "{source}");
    let target = TargetDataLayout::aarch64_unknown_linux_gnu();
    let plain = lower_unit_with_optimization(&unit, &target, false).unwrap();
    let (module, cutpoints) =
        lower_unit_with_cutpoints(&unit, &target, false, &[], |_, module, locations| {
            (module, locations.cutpoints(function).to_vec())
        })
        .unwrap();
    // The record changes no byte of the module. Another lowering keeps none.
    assert_eq!(render_module(&plain), render_module(&module));
    lower_unit_with_locations(&unit, &target, false, |_, _, locations| {
        assert!(locations.cutpoints(function).is_empty());
    })
    .unwrap();
    (module, cutpoints)
}

#[test]
fn each_loop_head_names_its_block_and_the_key_of_each_parameter() {
    let source = "int g(int x) { return x + 1; }\n\
                  int f(int n) {\n\
                      int total = 0;\n\
                      for (int i = 0; i < n; i++) total += g(i);\n\
                      while (n > 3) n -= 2;\n\
                      do { total += n; n >>= 1; } while (n != 0);\n\
                      return total;\n\
                  }\n";
    let (module, cutpoints) = lower(source, "f");
    // The entry, then the heads of the three loops in source order.
    assert_eq!(cutpoints.len(), 4);
    assert!(cutpoints[0].loop_span.is_none() && cutpoints[0].block == 0);
    assert!(cutpoints[1..].iter().all(|c| c.loop_span.is_some()));
    let function = module.functions.iter().find(|f| f.name == "f").unwrap();
    for cutpoint in &cutpoints {
        let block = &function.blocks[cutpoint.block as usize];
        assert_eq!(block.id, cutpoint.block);
        let ids = block.args.iter().map(|arg| arg.value.id);
        assert!(ids.eq(cutpoint.parameters.iter().map(|parameter| parameter.0)));
        // `f` calls `g`, so each block of `f` ends with the two tokens.
        let keys = cutpoint.parameters.iter().map(|parameter| parameter.1);
        let keys = keys.collect::<Vec<_>>();
        let [locals @ .., ParameterKey::Memory, ParameterKey::World] = &keys[..] else {
            panic!("tokens missing at block {}: {keys:?}", cutpoint.block);
        };
        assert!(locals
            .iter()
            .all(|key| matches!(key, ParameterKey::Local(_))));
    }
}

#[test]
fn a_loop_that_lowering_removes_has_no_head() {
    let source = "int f(int n) { if (0) { while (n) n--; } return n; }\n\
                  int g(int n) { return n; while (n) n--; }\n";
    for function in ["f", "g"] {
        let (_, cutpoints) = lower(source, function);
        assert_eq!(cutpoints.len(), 1, "{function}: only the entry");
        assert!(cutpoints[0].loop_span.is_none());
    }
}
