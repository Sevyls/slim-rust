//! A tiny serde deserializer over string pairs (route args, query strings, form bodies).
//! Structs/maps are read by name, tuples/sequences by position, a single value directly.
//! Strings are parsed into numbers and booleans as the target type asks.

use serde::de::value::{Error, MapDeserializer, SeqDeserializer};
use serde::de::{self, DeserializeOwned, IntoDeserializer, Visitor};
use serde::forward_to_deserialize_any;

pub fn from_pairs<T: DeserializeOwned>(pairs: &[(String, String)]) -> Result<T, Error> {
    T::deserialize(Pairs(pairs))
}

/// `a=1&b=x+y` → decoded pairs (PHP `urldecode` semantics).
pub fn urlencoded_pairs(s: &str) -> Vec<(String, String)> {
    s.split('&')
        .filter(|p| !p.is_empty())
        .map(|p| {
            let (k, v) = p.split_once('=').unwrap_or((p, ""));
            (crate::php::urldecode(k), crate::php::urldecode(v))
        })
        .collect()
}

struct Pairs<'a>(&'a [(String, String)]);

impl<'a> Pairs<'a> {
    fn single(&self) -> Result<Value<'a>, Error> {
        match self.0 {
            [(_, v)] => Ok(Value(v)),
            _ => Err(de::Error::custom(format!("expected 1 value, got {}", self.0.len()))),
        }
    }
    fn map(&self) -> MapDeserializer<'a, impl Iterator<Item = (&'a str, Value<'a>)>, Error> {
        MapDeserializer::new(self.0.iter().map(|(k, v)| (k.as_str(), Value(v))))
    }
    fn seq(&self) -> SeqDeserializer<impl Iterator<Item = Value<'a>>, Error> {
        SeqDeserializer::new(self.0.iter().map(|(_, v)| Value(v)))
    }
}

macro_rules! single {
    ($($m:ident)*) => {$(
        fn $m<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
            self.single()?.$m(visitor)
        }
    )*};
}

impl<'de> de::Deserializer<'de> for Pairs<'de> {
    type Error = Error;

    fn deserialize_any<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        visitor.visit_map(self.map())
    }
    fn deserialize_struct<V: Visitor<'de>>(self, _: &str, _: &[&str], visitor: V) -> Result<V::Value, Error> {
        visitor.visit_map(self.map())
    }
    fn deserialize_seq<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        visitor.visit_seq(self.seq())
    }
    fn deserialize_tuple<V: Visitor<'de>>(self, _: usize, visitor: V) -> Result<V::Value, Error> {
        visitor.visit_seq(self.seq())
    }
    fn deserialize_tuple_struct<V: Visitor<'de>>(self, _: &str, _: usize, visitor: V) -> Result<V::Value, Error> {
        visitor.visit_seq(self.seq())
    }
    fn deserialize_newtype_struct<V: Visitor<'de>>(self, _: &str, visitor: V) -> Result<V::Value, Error> {
        visitor.visit_newtype_struct(self)
    }
    fn deserialize_option<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        if self.0.is_empty() { visitor.visit_none() } else { visitor.visit_some(self) }
    }
    fn deserialize_enum<V: Visitor<'de>>(self, n: &'static str, v: &'static [&'static str], visitor: V) -> Result<V::Value, Error> {
        self.single()?.deserialize_enum(n, v, visitor)
    }
    single!(deserialize_bool deserialize_i8 deserialize_i16 deserialize_i32 deserialize_i64 deserialize_u8
        deserialize_u16 deserialize_u32 deserialize_u64 deserialize_f32 deserialize_f64 deserialize_char
        deserialize_str deserialize_string);
    forward_to_deserialize_any! { i128 u128 bytes byte_buf unit unit_struct map identifier ignored_any }
}

struct Value<'a>(&'a str);

impl<'de> IntoDeserializer<'de, Error> for Value<'de> {
    type Deserializer = Self;
    fn into_deserializer(self) -> Self {
        self
    }
}

macro_rules! parse {
    ($($m:ident $visit:ident)*) => {$(
        fn $m<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
            visitor.$visit(self.0.parse().map_err(|e| de::Error::custom(format!("{:?}: {e}", self.0)))?)
        }
    )*};
}

impl<'de> de::Deserializer<'de> for Value<'de> {
    type Error = Error;

    fn deserialize_any<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        visitor.visit_borrowed_str(self.0)
    }
    fn deserialize_option<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        visitor.visit_some(self)
    }
    fn deserialize_newtype_struct<V: Visitor<'de>>(self, _: &str, visitor: V) -> Result<V::Value, Error> {
        visitor.visit_newtype_struct(self)
    }
    fn deserialize_enum<V: Visitor<'de>>(self, _: &str, _: &[&str], visitor: V) -> Result<V::Value, Error> {
        visitor.visit_enum(self.0.into_deserializer())
    }
    parse!(deserialize_bool visit_bool deserialize_i8 visit_i8 deserialize_i16 visit_i16 deserialize_i32 visit_i32
        deserialize_i64 visit_i64 deserialize_u8 visit_u8 deserialize_u16 visit_u16 deserialize_u32 visit_u32
        deserialize_u64 visit_u64 deserialize_f32 visit_f32 deserialize_f64 visit_f64 deserialize_char visit_char);
    forward_to_deserialize_any! { i128 u128 str string bytes byte_buf unit unit_struct seq tuple tuple_struct map struct identifier ignored_any }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::Deserialize;

    fn p(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
        pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
    }

    #[test]
    fn named_positional_and_single() {
        // SPEC: EXT-4
        #[derive(Deserialize, Debug, PartialEq)]
        struct Args {
            id: u32,
            slug: String,
            draft: Option<bool>,
        }
        let pairs = p(&[("id", "42"), ("slug", "hello")]);
        assert_eq!(from_pairs::<Args>(&pairs).unwrap(), Args { id: 42, slug: "hello".into(), draft: None });
        assert_eq!(from_pairs::<(u32, String)>(&pairs).unwrap(), (42, "hello".into()));
        assert_eq!(from_pairs::<u64>(&p(&[("id", "7")])).unwrap(), 7);
        assert_eq!(from_pairs::<String>(&p(&[("id", "7")])).unwrap(), "7");
        assert!(from_pairs::<u32>(&p(&[("id", "x")])).is_err());
        assert_eq!(urlencoded_pairs("a=1&b=x+y%21"), p(&[("a", "1"), ("b", "x y!")]));
    }
}
