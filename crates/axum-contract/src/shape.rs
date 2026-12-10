//! Which objects in a JSON body a type reads as a plain struct, and with which keys.
//!
//! serde reads a struct without `#[serde(flatten)]` with `deserialize_struct`, which names every
//! key the struct reads (after renames). A struct with a flattened field, a map or an enum reads
//! a map instead. [`structs`] reads a value as `T` once more and records, by the object's path in
//! the value, the keys of each plain struct, so that [`client_path`](crate::extract::client_path)
//! knows where a field cannot have been flattened.

use std::collections::BTreeMap;

use serde::de::value::Error;
use serde::de::{
    self, DeserializeSeed, Deserializer, EnumAccess, IntoDeserializer, MapAccess, SeqAccess,
    VariantAccess, Visitor,
};
use serde_json::{Map, Value};

/// The keys each plain struct in `value` reads, by the path of its object.
pub(crate) type Structs = BTreeMap<Vec<String>, &'static [&'static str]>;

/// Reads `value` as `T` and records its plain structs. Stops at the first error; what was
/// recorded until then stays.
pub(crate) fn structs<T: de::DeserializeOwned>(value: &Value) -> Structs {
    let mut found = Structs::new();
    let _ = T::deserialize(Node {
        value,
        path: Vec::new(),
        found: &mut found,
    });
    found
}

struct Node<'a, 'r> {
    value: &'a Value,
    path: Vec<String>,
    found: &'r mut Structs,
}

impl Node<'_, '_> {
    fn object<'de, V: Visitor<'de>>(
        self,
        map: &Map<String, Value>,
        visitor: V,
    ) -> Result<V::Value, Error> {
        visitor.visit_map(Entries {
            iter: map.iter(),
            pending: None,
            path: self.path,
            found: self.found,
        })
    }
}

fn unreadable() -> Error {
    de::Error::custom("not readable")
}

impl<'de> Deserializer<'de> for Node<'_, '_> {
    type Error = Error;

    fn deserialize_any<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        match self.value {
            Value::Null => visitor.visit_unit(),
            Value::Bool(b) => visitor.visit_bool(*b),
            Value::Number(n) => {
                if let Some(n) = n.as_u64() {
                    visitor.visit_u64(n)
                } else if let Some(n) = n.as_i64() {
                    visitor.visit_i64(n)
                } else {
                    visitor.visit_f64(n.as_f64().unwrap_or(f64::NAN))
                }
            }
            Value::String(s) => visitor.visit_str(s),
            Value::Array(items) => visitor.visit_seq(Items {
                iter: items.iter().enumerate(),
                path: self.path,
                found: self.found,
            }),
            Value::Object(map) => self.object(map, visitor),
        }
    }

    fn deserialize_option<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        if self.value.is_null() {
            visitor.visit_none()
        } else {
            visitor.visit_some(self)
        }
    }

    fn deserialize_newtype_struct<V: Visitor<'de>>(
        self,
        _name: &'static str,
        visitor: V,
    ) -> Result<V::Value, Error> {
        visitor.visit_newtype_struct(self)
    }

    fn deserialize_struct<V: Visitor<'de>>(
        self,
        _name: &'static str,
        fields: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, Error> {
        if let Value::Object(map) = self.value {
            self.found.insert(self.path.clone(), fields);
            self.object(map, visitor)
        } else {
            self.deserialize_any(visitor)
        }
    }

    fn deserialize_enum<V: Visitor<'de>>(
        self,
        _name: &'static str,
        _variants: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, Error> {
        match self.value {
            Value::String(variant) => visitor.visit_enum(variant.as_str().into_deserializer()),
            // The body was read as `T` already, so this is a variant's one key.
            Value::Object(map) => {
                let (variant, value) = map.iter().next().ok_or_else(unreadable)?;
                let mut path = self.path;
                path.push(variant.clone());
                visitor.visit_enum(Variant {
                    variant,
                    node: Node {
                        value,
                        path,
                        found: self.found,
                    },
                })
            }
            _ => Err(unreadable()),
        }
    }

    serde::forward_to_deserialize_any! {
        bool i8 i16 i32 i64 i128 u8 u16 u32 u64 u128 f32 f64 char str string bytes byte_buf
        unit unit_struct seq tuple tuple_struct map identifier ignored_any
    }
}

struct Entries<'a, 'r> {
    iter: serde_json::map::Iter<'a>,
    pending: Option<(&'a String, &'a Value)>,
    path: Vec<String>,
    found: &'r mut Structs,
}

impl<'de> MapAccess<'de> for Entries<'_, '_> {
    type Error = Error;

    fn next_key_seed<K: DeserializeSeed<'de>>(
        &mut self,
        seed: K,
    ) -> Result<Option<K::Value>, Error> {
        let Some((key, value)) = self.iter.next() else {
            return Ok(None);
        };
        self.pending = Some((key, value));
        seed.deserialize(key.as_str().into_deserializer()).map(Some)
    }

    fn next_value_seed<V: DeserializeSeed<'de>>(&mut self, seed: V) -> Result<V::Value, Error> {
        let (key, value) = self.pending.take().ok_or_else(unreadable)?;
        let mut path = self.path.clone();
        path.push(key.clone());
        seed.deserialize(Node {
            value,
            path,
            found: self.found,
        })
    }
}

struct Items<'a, 'r> {
    iter: std::iter::Enumerate<std::slice::Iter<'a, Value>>,
    path: Vec<String>,
    found: &'r mut Structs,
}

impl<'de> SeqAccess<'de> for Items<'_, '_> {
    type Error = Error;

    fn next_element_seed<T: DeserializeSeed<'de>>(
        &mut self,
        seed: T,
    ) -> Result<Option<T::Value>, Error> {
        let Some((index, value)) = self.iter.next() else {
            return Ok(None);
        };
        let mut path = self.path.clone();
        path.push(index.to_string());
        seed.deserialize(Node {
            value,
            path,
            found: self.found,
        })
        .map(Some)
    }
}

struct Variant<'a, 'r> {
    variant: &'a str,
    node: Node<'a, 'r>,
}

impl<'de, 'a, 'r> EnumAccess<'de> for Variant<'a, 'r> {
    type Error = Error;
    type Variant = Node<'a, 'r>;

    fn variant_seed<S: DeserializeSeed<'de>>(
        self,
        seed: S,
    ) -> Result<(S::Value, Node<'a, 'r>), Error> {
        let variant = seed.deserialize(self.variant.into_deserializer())?;
        Ok((variant, self.node))
    }
}

impl<'de> VariantAccess<'de> for Node<'_, '_> {
    type Error = Error;

    fn unit_variant(self) -> Result<(), Error> {
        Ok(())
    }

    fn newtype_variant_seed<T: DeserializeSeed<'de>>(self, seed: T) -> Result<T::Value, Error> {
        seed.deserialize(self)
    }

    fn tuple_variant<V: Visitor<'de>>(self, _len: usize, visitor: V) -> Result<V::Value, Error> {
        self.deserialize_any(visitor)
    }

    fn struct_variant<V: Visitor<'de>>(
        self,
        fields: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, Error> {
        self.deserialize_struct("", fields, visitor)
    }
}
