//! That the node keeps every bundle of the library as the library has it.

use super::*;
use crate::rule::FaultRule;

#[test]
fn every_bundle_of_the_library_is_there_byte_for_byte_after_a_restart() {
    let mut node = Node::new();
    let bundles: Vec<_> = open_control_library::bundles().iter().collect();
    let by = node.by();
    for (number, bundle) in (0..).zip(&bundles) {
        let identity = ProgramIdentity {
            key: ProgramKey::of(bundle.graph()),
            ..MADE.identity()
        };
        let rule = LibraryRule::of(bundle, &identity).unwrap();
        let fresh = id(number);
        let program = node
            .writer
            .change(|change| take_in(change, &rule, fresh, &by));
        assert_eq!(program, Ok(fresh), "{}", bundle.id());
    }

    let mut node = node.restarted();
    let count = i64::try_from(bundles.len()).unwrap();
    assert_eq!(node.rows(), [count, count, count, 2 * count]);
    for (number, bundle) in (0..).zip(bundles) {
        let key = ProgramKey::of(bundle.graph());
        let found = node.read(|moment| revision(moment, key)).unwrap().unwrap();
        assert_eq!(found.program.id, id(number));
        assert_eq!(found.program.bundle_id.as_deref(), Some(bundle.id()));
        assert!(found.cxf == bundle.graph(), "{}", bundle.id());
        let files = [
            (FileKind::Card, bundle.card().as_bytes()),
            (FileKind::Vectors, bundle.vectors()),
        ];
        for (kind, content) in files {
            let digest = Digest::of(content);
            let found = node.read(|moment| file(moment, key, kind, digest));
            assert!(
                found.unwrap().unwrap().content == content,
                "{}",
                bundle.id()
            );
        }
    }
}

/// What a binding and an event name is what the engine runs.
#[test]
fn a_rule_that_runs_is_the_revision_with_its_key() {
    let bundle = open_control_library::bundle("AHU-0039").unwrap();
    let rule = FaultRule::load(bundle).unwrap();
    let identity = rule.identity();
    let mut node = Node::new();
    let by = node.by();
    let taken_in = LibraryRule::of(bundle, identity).unwrap();
    let program = node
        .writer
        .change(|change| take_in(change, &taken_in, id(1), &by));
    assert_eq!(program, Ok(id(1)));
    let found = node.read(|moment| identities(moment, identity.key));
    assert_eq!(found, Ok(vec![identity.clone()]));
    let found = node
        .read(|moment| revision(moment, identity.key))
        .unwrap()
        .unwrap();
    let mut engine = oce_api::Engine::new();
    engine.load_cxf(&found.cxf).unwrap();
    assert_eq!(
        engine.content_id().unwrap().to_string(),
        identity.content_id
    );
}
