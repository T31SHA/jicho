use jicho_core::approvals::{ApprovalEngine, Device, RemoteDecision, Resolution, Risk, Scope};
use proptest::prelude::*;
use ring::rand::SystemRandom;
use ring::signature::{EcdsaKeyPair, KeyPair, ECDSA_P256_SHA256_ASN1_SIGNING};

fn key_pair() -> EcdsaKeyPair {
    let rng = SystemRandom::new();
    let doc = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_ASN1_SIGNING, &rng).unwrap();
    EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_ASN1_SIGNING, doc.as_ref(), &rng).unwrap()
}

fn signed(pair: &EcdsaKeyPair, id: &str, req: &jicho_core::approvals::ApprovalReq, decision: &str) -> RemoteDecision {
    let mut result = RemoteDecision {
        approval_id: id.into(), nonce_hex: req.nonce_hex.clone(), decision: decision.into(), scope: Scope::Once,
        device_id: "device".into(), input_digest_hex: req.input_digest_hex.clone(), sig: Vec::new(),
    };
    result.sig = pair.sign(&SystemRandom::new(), &result.canonical()).unwrap().as_ref().to_vec();
    result
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 10_000, .. ProptestConfig::default() })]

    #[test]
    fn allows_only_follow_approved_paths(ops in prop::collection::vec((0u8..12, 0u8..4, -20i16..1200i16), 1..35)) {
        let pair = key_pair();
        let mut engine = ApprovalEngine::new();
        engine.add_device(Device { id: "device".into(), public_key: pair.public_key().as_ref().to_vec(), biometric: true, revoked: false });
        let mut reqs: Vec<Option<jicho_core::approvals::ApprovalReq>> = vec![None; 4];
        let mut explicitly_allowed = vec![false; 4];

        for (step, (op, slot, offset)) in ops.into_iter().enumerate() {
            let slot = slot as usize;
            let id = format!("approval-{slot}");
            let now = 10_000 + step as i64 * 2_000 + i64::from(offset);
            match op {
                0 => {
                    let risk = if step % 2 == 0 { Risk::Exec } else { Risk::Read };
                    reqs[slot] = Some(engine.request_for(&id, format!("input-{step}").as_bytes(), risk, [step as u8; 16], now, 1000));
                    explicitly_allowed[slot] = false;
                }
                1 | 2 => {
                    if let Ok(resolution) = engine.resolve_local(&id, op == 1, Scope::Once, now) {
                        if matches!(resolution, Resolution::Allowed { .. }) {
                            explicitly_allowed[slot] = true;
                            prop_assert_eq!(resolution, Resolution::Allowed { scope: Scope::Once });
                        }
                    }
                }
                3..=9 => if let Some(req) = reqs[slot].as_ref() {
                    let mut decision = signed(&pair, &id, req, "allow");
                    match op {
                        4 => { engine.revoke("device"); }
                        5 => { decision.decision = "permit".into(); }
                        6 => { decision.nonce_hex.push('0'); }
                        7 => { decision.input_digest_hex = "00".repeat(32); }
                        8 => {
                            engine.add_device(Device { id: "device".into(), public_key: pair.public_key().as_ref().to_vec(), biometric: false, revoked: false });
                            let result = engine.resolve_remote(&decision, now);
                            if req.risk == Risk::Exec {
                                prop_assert!(result.is_err(), "a low-risk key allowed an exec request");
                            } else if matches!(result, Ok(Resolution::Allowed { .. })) {
                                explicitly_allowed[slot] = true;
                            }
                            engine.add_device(Device { id: "device".into(), public_key: pair.public_key().as_ref().to_vec(), biometric: true, revoked: false });
                            continue;
                        }
                        _ => {}
                    }
                    if op == 3 {
                        // The decision is signed over the exact fields and has a live request.
                        if matches!(engine.resolve_remote(&decision, now), Ok(Resolution::Allowed { .. })) {
                            explicitly_allowed[slot] = true;
                        }
                    } else if op == 9 {
                        let first = engine.resolve_remote(&decision, now);
                        let replay = engine.resolve_remote(&decision, now);
                        if matches!(first, Ok(Resolution::Allowed { .. })) {
                            prop_assert_eq!(replay.unwrap_err(), jicho_core::approvals::RejectReason::AlreadyResolved);
                            explicitly_allowed[slot] = true;
                        }
                    } else if let Ok(Resolution::Allowed { .. }) = engine.resolve_remote(&decision, now) {
                        prop_assert!(false, "an unchecked remote decision allowed");
                    }
                },
                10 | 11 => {
                    if op == 10 {
                        for (_, resolution) in engine.expire_due(now) {
                            prop_assert_eq!(resolution, Resolution::Deferred);
                        }
                    } else if let Some(resolution) = engine.withdraw(&id) {
                        prop_assert_eq!(resolution, Resolution::Deferred);
                    }
                }
                _ => unreachable!("operation strategy only generates values from 0 through 11"),
            }
        }
    }
}
