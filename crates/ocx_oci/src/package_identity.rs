// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

use serde::Serialize;
use serde::ser::SerializeStruct;

use super::{Digest, PackageRef, PinnedPackageRef};

/// The artifact an identity pinned, with its digest.
///
/// Built only by [`Pin::new`], so the pinned identifier and the digest cannot disagree.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, schemars::JsonSchema)]
pub struct Pin {
    /// The one artifact the identity pinned.
    pinned_identifier: PinnedPackageRef,
    /// The digest of `pinned_identifier`.
    digest: Digest,
}

impl Pin {
    /// Pins `pinned` and takes its digest.
    pub fn new(pinned: PinnedPackageRef) -> Self {
        Self {
            digest: pinned.digest(),
            pinned_identifier: pinned,
        }
    }
}

/// A package as the caller addressed it, and the artifact it pinned, for a row whose digest is always known.
///
/// Built from an identifier and a digest only, so `pinned_identifier == identifier + "@" + digest`
/// holds by construction and `identifier` never carries a digest. Flatten it into a report row:
/// `identifier`, `pinned_identifier` and `digest` are all required in the schema.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, schemars::JsonSchema)]
pub struct PinnedIdentity {
    /// The package as the caller addressed it, without a digest.
    identifier: PackageRef,
    #[serde(flatten)]
    pin: Pin,
}

impl PinnedIdentity {
    /// `identifier` pinned to `digest`; a digest on `identifier` is dropped.
    pub fn new(identifier: PackageRef, digest: Digest) -> Self {
        let identifier = identifier.without_digest();
        let pin = Pin::new(PinnedPackageRef::pin(&identifier, digest));
        Self { identifier, pin }
    }

    /// The identity of `pinned`: its reference without the digest, plus the pin.
    pub fn from_pinned(pinned: &PinnedPackageRef) -> Self {
        Self::new(pinned.as_identifier().clone(), pinned.digest())
    }

    /// The package as named, never carrying a digest.
    pub fn identifier(&self) -> &PackageRef {
        &self.identifier
    }

    /// The pinned digest.
    pub fn digest(&self) -> &Digest {
        &self.pin.digest
    }

    /// The pinned reference: `identifier` plus the digest.
    pub fn pinned_identifier(&self) -> &PinnedPackageRef {
        &self.pin.pinned_identifier
    }
}

impl From<PinnedIdentity> for PackageIdentity {
    fn from(identity: PinnedIdentity) -> Self {
        Self {
            identifier: identity.identifier,
            pin: Some(identity.pin),
        }
    }
}

/// A package as the caller addressed it, and the artifact it pinned when it pinned one.
///
/// `identifier` is the reference as named (registry, repository, tag) and never carries a digest:
/// every constructor strips one. The digest lives in the [`Pin`], so
/// `pinned_identifier == identifier + "@" + digest`.
///
/// Flatten it into a report row: an unpinned identity writes `identifier` only, a pinned one
/// writes `identifier`, `pinned_identifier` and `digest`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, schemars::JsonSchema)]
pub struct PackageIdentity {
    /// The package as the caller addressed it, without a digest.
    identifier: PackageRef,
    #[serde(flatten, skip_serializing_if = "Option::is_none")]
    pin: Option<Pin>,
}

impl PackageIdentity {
    /// An identity that pinned no artifact; a digest on `identifier` is dropped.
    pub fn unpinned(identifier: PackageRef) -> Self {
        Self {
            identifier: identifier.without_digest(),
            pin: None,
        }
    }

    /// An identity of `identifier` pinned to `digest`, for a report that learned the digest by resolving it.
    pub fn at_digest(identifier: PackageRef, digest: Digest) -> Self {
        PinnedIdentity::new(identifier, digest).into()
    }

    /// The identity of `pinned`: its reference without the digest, plus the pin.
    pub fn from_pinned(pinned: &PinnedPackageRef) -> Self {
        PinnedIdentity::from_pinned(pinned).into()
    }

    /// The identity of a request reference: pinned when it names a digest, unpinned otherwise.
    pub fn from_request(request: &PackageRef) -> Self {
        match PinnedPackageRef::try_from(request.clone()) {
            Ok(pinned) => Self::from_pinned(&pinned),
            Err(_) => Self::unpinned(request.clone()),
        }
    }

    /// The package as named, never carrying a digest.
    pub fn identifier(&self) -> &PackageRef {
        &self.identifier
    }

    /// The pinned digest, when the identity pinned an artifact.
    pub fn digest(&self) -> Option<&Digest> {
        self.pin.as_ref().map(|pin| &pin.digest)
    }

    /// The number of keys [`serialize_fields`](Self::serialize_fields) writes: 1 unpinned, 3 pinned.
    pub fn field_count(&self) -> usize {
        if self.pin.is_some() { 3 } else { 1 }
    }

    /// Writes this identity's keys into a struct a hand-written `Serialize` is building.
    pub fn serialize_fields<S: SerializeStruct>(&self, state: &mut S) -> Result<(), S::Error> {
        state.serialize_field("identifier", &self.identifier)?;
        if let Some(pin) = &self.pin {
            state.serialize_field("pinned_identifier", &pin.pinned_identifier)?;
            state.serialize_field("digest", &pin.digest)?;
        }
        Ok(())
    }

    /// The property schemas of the three keys, for a hand-written `JsonSchema` to inline.
    ///
    /// # Panics
    ///
    /// Never for this type: the derive always emits an object schema with a `properties`
    /// table. A silent empty map here would publish a schema that lacks the identity keys.
    pub fn schema_properties(generator: &mut schemars::SchemaGenerator) -> serde_json::Map<String, serde_json::Value> {
        <Self as schemars::JsonSchema>::json_schema(generator)
            .get("properties")
            .and_then(serde_json::Value::as_object)
            .cloned()
            .expect("the derived PackageIdentity schema is an object with a properties table")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::Serializer;
    use serde_json::json;

    fn id() -> PackageRef {
        PackageRef::new_registry("cmake", "example.com").clone_with_tag("3.28")
    }

    fn pinned() -> PinnedPackageRef {
        PinnedPackageRef::pin(&id(), Digest::Sha256("a".repeat(64)))
    }

    #[derive(Serialize, schemars::JsonSchema)]
    struct PinnedRow {
        #[serde(flatten)]
        id: PinnedIdentity,
        other: u32,
    }

    #[derive(Serialize, schemars::JsonSchema)]
    struct Row {
        #[serde(flatten)]
        id: PackageIdentity,
        other: u32,
    }

    struct Hand {
        id: PackageIdentity,
        extra: u8,
    }

    impl Serialize for Hand {
        fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
            let mut s = serializer.serialize_struct("Hand", self.id.field_count() + 1)?;
            self.id.serialize_fields(&mut s)?;
            s.serialize_field("extra", &self.extra)?;
            s.end()
        }
    }

    fn digest() -> Digest {
        Digest::Sha256("a".repeat(64))
    }

    #[test]
    fn constructors_strip_a_digest_from_the_identifier() {
        let with_digest = id().clone_with_digest(digest());
        let unpinned = serde_json::to_value(PackageIdentity::unpinned(with_digest.clone())).unwrap();
        assert_eq!(unpinned, json!({"identifier": id().to_string()}));
        let pinned = serde_json::to_value(PackageIdentity::at_digest(with_digest, digest())).unwrap();
        assert_eq!(pinned["identifier"], json!(id().to_string()));
    }

    #[test]
    fn at_digest_keeps_the_tag_and_drops_a_digest_the_request_named() {
        let other = Digest::Sha256("b".repeat(64));
        let value = serde_json::to_value(PackageIdentity::at_digest(id().clone_with_digest(other), digest())).unwrap();
        assert_eq!(value["identifier"], json!(id().to_string()));
        assert_eq!(value["digest"], json!(digest().to_string()));
        assert_eq!(
            value["pinned_identifier"],
            json!(format!("{}@{}", id(), digest())),
            "the pin is the digest the caller resolved, not the one the request named"
        );
    }

    #[test]
    fn from_pinned_is_the_tagged_identifier_plus_the_digest() {
        let p = pinned();
        let value = serde_json::to_value(PackageIdentity::from_pinned(&p)).unwrap();
        assert_eq!(value["identifier"], json!(id().to_string()));
        assert_eq!(
            value["pinned_identifier"],
            json!(format!(
                "{}@{}",
                value["identifier"].as_str().unwrap(),
                value["digest"].as_str().unwrap()
            ))
        );
    }

    #[test]
    fn from_request_with_tag_and_digest_keeps_the_tag_and_pins() {
        let request = id().clone_with_digest(digest());
        let value = serde_json::to_value(PackageIdentity::from_request(&request)).unwrap();
        assert_eq!(value["identifier"], json!(id().to_string()));
        assert_eq!(value["pinned_identifier"], json!(request.to_string()));
        assert_eq!(value["digest"], json!(digest().to_string()));
    }

    #[test]
    fn from_request_with_a_digest_only_has_no_tag() {
        let bare = PackageRef::new_registry("cmake", "example.com");
        let request = bare.clone_with_digest(digest());
        let value = serde_json::to_value(PackageIdentity::from_request(&request)).unwrap();
        assert_eq!(value["identifier"], json!(bare.to_string()));
        assert!(!value["identifier"].as_str().unwrap().contains('@'));
        assert_eq!(value["pinned_identifier"], json!(request.to_string()));
    }

    #[test]
    fn accessors_read_the_digest_free_identifier_and_the_pin() {
        let pinned_identity = PackageIdentity::at_digest(id().clone_with_digest(digest()), digest());
        assert_eq!(pinned_identity.identifier(), &id());
        assert_eq!(pinned_identity.digest(), Some(&digest()));
        assert_eq!(PackageIdentity::unpinned(id()).digest(), None);
    }

    #[test]
    fn from_request_without_a_digest_is_unpinned() {
        let value = serde_json::to_value(PackageIdentity::from_request(&id())).unwrap();
        assert_eq!(value, json!({"identifier": id().to_string()}));
    }

    #[test]
    fn unpinned_serialises_identifier_only() {
        let value = serde_json::to_value(PackageIdentity::unpinned(id())).unwrap();
        assert_eq!(value, json!({"identifier": id().to_string()}));
    }

    #[test]
    fn pinned_serialises_three_keys() {
        let p = pinned();
        let value = serde_json::to_value(PackageIdentity::from_pinned(&p)).unwrap();
        let object = value.as_object().unwrap();
        let keys: Vec<_> = object.keys().map(String::as_str).collect();
        assert_eq!(keys, ["identifier", "pinned_identifier", "digest"]);
        assert_eq!(object["pinned_identifier"], json!(p.to_string()));
        assert_eq!(object["digest"], json!(p.digest().to_string()));
    }

    #[test]
    fn flattened_option_pin_inlines_three_optional_properties() {
        let schema = schemars::SchemaGenerator::default().into_root_schema_for::<Row>();
        let value = serde_json::to_value(&schema).unwrap();
        let mut props: Vec<_> = value["properties"].as_object().unwrap().keys().cloned().collect();
        props.sort();
        assert_eq!(props, ["digest", "identifier", "other", "pinned_identifier"]);
        // Every key a real row writes is a property the schema declares.
        let row = serde_json::to_value(Row {
            id: PackageIdentity::from_pinned(&pinned()),
            other: 1,
        })
        .unwrap();
        assert!(row.as_object().unwrap().keys().all(|k| props.contains(k)));
        let required: Vec<_> = value["required"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap())
            .collect();
        assert!(required.contains(&"identifier") && required.contains(&"other"));
        assert!(!required.contains(&"pinned_identifier") && !required.contains(&"digest"));
        // The identity keys reference shared definitions, so a missing table means the reader is wrong.
        let defs = value["$defs"].as_object().unwrap();
        assert!(!defs.is_empty());
        for name in ["PackageIdentity", "Pin"] {
            assert!(!defs.contains_key(name), "{name} must be inlined");
        }
        for key in ["identifier", "pinned_identifier", "digest"] {
            assert_never_null(&value["properties"][key], key);
        }
    }

    /// An absent key is the only way a value is missing, so the property schema admits no null.
    fn assert_never_null(property: &serde_json::Value, key: &str) {
        let text = property.to_string();
        assert!(!text.contains("\"null\""), "{key} must never be null: {text}");
        assert!(
            property.get("anyOf").is_none() && property.get("oneOf").is_none(),
            "{key}: {text}"
        );
    }

    #[test]
    fn schema_properties_are_the_keys_a_pinned_row_writes_and_the_derive_declares() {
        let mut generator = schemars::SchemaGenerator::default();
        let properties = PackageIdentity::schema_properties(&mut generator);
        let mut keys: Vec<_> = properties.keys().map(String::as_str).collect();
        keys.sort_unstable();
        assert_eq!(keys, ["digest", "identifier", "pinned_identifier"]);

        let row = serde_json::to_value(Hand {
            id: PackageIdentity::from_pinned(&pinned()),
            extra: 0,
        })
        .unwrap();
        let mut written: Vec<_> = row.as_object().unwrap().keys().map(String::as_str).collect();
        written.retain(|key| *key != "extra");
        written.sort_unstable();
        assert_eq!(keys, written);

        let schema = schemars::SchemaGenerator::default().into_root_schema_for::<Row>();
        let value = serde_json::to_value(&schema).unwrap();
        for key in keys {
            assert_eq!(properties[key], value["properties"][key], "{key}");
            assert_never_null(&properties[key], key);
        }
    }

    #[test]
    fn a_pinned_identity_derives_its_pin_from_the_identifier_and_the_digest() {
        // The request names another digest and the tag a pin would carry; neither reaches the row.
        let request = id().clone_with_digest(Digest::Sha256("b".repeat(64)));
        let value = serde_json::to_value(PinnedIdentity::new(request, digest())).unwrap();
        assert_eq!(
            value,
            json!({
                "identifier": id().to_string(),
                "pinned_identifier": format!("{}@{}", id(), digest()),
                "digest": digest().to_string(),
            })
        );
    }

    #[test]
    fn from_pinned_keeps_the_identifier_tag_and_the_pin_digest() {
        let identity = PinnedIdentity::from_pinned(&pinned());
        assert_eq!(identity.identifier(), &id());
        assert_eq!(identity.digest(), &digest());
        assert_eq!(identity.pinned_identifier(), &pinned());
    }

    #[test]
    fn a_flattened_pinned_identity_requires_all_three_keys_and_the_optional_one_requires_only_the_identifier() {
        let required = |schema: serde_json::Value| -> Vec<String> {
            schema["required"]
                .as_array()
                .unwrap()
                .iter()
                .map(|v| v.as_str().unwrap().to_owned())
                .collect()
        };
        let pinned_schema =
            serde_json::to_value(schemars::SchemaGenerator::default().into_root_schema_for::<PinnedRow>()).unwrap();
        let mut pinned_required = required(pinned_schema.clone());
        pinned_required.sort();
        assert_eq!(pinned_required, ["digest", "identifier", "other", "pinned_identifier"]);
        for key in ["identifier", "pinned_identifier", "digest"] {
            assert_never_null(&pinned_schema["properties"][key], key);
        }
        let optional_schema =
            serde_json::to_value(schemars::SchemaGenerator::default().into_root_schema_for::<Row>()).unwrap();
        let mut optional_required = required(optional_schema);
        optional_required.sort();
        assert_eq!(optional_required, ["identifier", "other"]);
    }

    #[test]
    fn field_count_is_one_unpinned_and_three_pinned() {
        assert_eq!(PackageIdentity::unpinned(id()).field_count(), 1);
        assert_eq!(PackageIdentity::from_pinned(&pinned()).field_count(), 3);
    }

    #[test]
    fn serialize_fields_matches_derive() {
        for identity in [PackageIdentity::unpinned(id()), PackageIdentity::from_pinned(&pinned())] {
            let derived = serde_json::to_string(&Row {
                id: identity.clone(),
                other: 7,
            })
            .unwrap();
            let hand = serde_json::to_string(&Hand { id: identity, extra: 7 }).unwrap();
            assert_eq!(derived.replace("\"other\"", "\"extra\""), hand);
        }
    }
}
