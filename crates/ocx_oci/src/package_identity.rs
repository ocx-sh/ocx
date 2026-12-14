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

/// A package as the caller addressed it, and the artifact it pinned when it pinned one.
///
/// Flatten it into a report row: an unpinned identity writes `identifier` only, a pinned one
/// writes `identifier`, `pinned_identifier` and `digest`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, schemars::JsonSchema)]
pub struct PackageIdentity {
    /// The package as the caller addressed it.
    identifier: PackageRef,
    #[serde(flatten, skip_serializing_if = "Option::is_none")]
    pin: Option<Pin>,
}

impl PackageIdentity {
    /// An identity that pinned no artifact.
    pub fn unpinned(identifier: PackageRef) -> Self {
        Self { identifier, pin: None }
    }

    /// An identity that pinned `pinned`.
    pub fn pinned(identifier: PackageRef, pinned: PinnedPackageRef) -> Self {
        Self {
            identifier,
            pin: Some(Pin::new(pinned)),
        }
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

    #[test]
    fn unpinned_serialises_identifier_only() {
        let value = serde_json::to_value(PackageIdentity::unpinned(id())).unwrap();
        assert_eq!(value, json!({"identifier": id().to_string()}));
    }

    #[test]
    fn pinned_serialises_three_keys() {
        let p = pinned();
        let value = serde_json::to_value(PackageIdentity::pinned(id(), p.clone())).unwrap();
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
            id: PackageIdentity::pinned(id(), pinned()),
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
            id: PackageIdentity::pinned(id(), pinned()),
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
    fn field_count_is_one_unpinned_and_three_pinned() {
        assert_eq!(PackageIdentity::unpinned(id()).field_count(), 1);
        assert_eq!(PackageIdentity::pinned(id(), pinned()).field_count(), 3);
    }

    #[test]
    fn serialize_fields_matches_derive() {
        for identity in [PackageIdentity::unpinned(id()), PackageIdentity::pinned(id(), pinned())] {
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
