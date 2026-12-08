use jicho_core::approvals::{ApprovalEngine, Device, RemoteDecision, Risk, Scope};
use serde_json::Value;

fn unhex(value: &str) -> Vec<u8> {
    value.as_bytes().chunks_exact(2).map(|pair| {
        u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap()
    }).collect()
}

#[test]
fn decision_v2_canonical_json_and_signatures_match_shared_vectors() {
    // Kotlin will read this same file.
    let vectors: Value = serde_json::from_str(include_str!("vectors/decision_v2.json")).unwrap();
    for vector in vectors["vectors"].as_array().unwrap() {
        let value = &vector["decision"];
        let decision = RemoteDecision {
            approval_id: value["approval_id"].as_str().unwrap().into(),
            nonce_hex: value["nonce_hex"].as_str().unwrap().into(),
            decision: value["decision"].as_str().unwrap().into(),
            scope: match value["scope"].as_str().unwrap() { "once" => Scope::Once, "session" => Scope::Session, _ => panic!("unknown scope") },
            device_id: value["device_id"].as_str().unwrap().into(),
            input_digest_hex: value["input_digest_hex"].as_str().unwrap().into(),
            sig: unhex(vector["signature_hex"].as_str().unwrap()),
        };
        assert_eq!(decision.canonical(), vector["canonical"].as_str().unwrap().as_bytes());

        let public_key = unhex(vector["public_key_hex"].as_str().unwrap());
        let mut engine = ApprovalEngine::new();
        engine.add_device(Device { id: decision.device_id.clone(), public_key, biometric: true, revoked: false });
        let nonce: [u8; 16] = unhex(&decision.nonce_hex).try_into().unwrap();
        engine.request(&decision.approval_id, b"vector input", Risk::Read, nonce, 1_000);
        let result = engine.resolve_remote(&decision, 1_001);
        if vector["expected_verify"].as_bool().unwrap() {
            assert!(matches!(result, Ok(_)), "valid vector was rejected: {result:?}");
        } else {
            assert!(result.is_err(), "tampered vector was accepted");
        }
    }
}
