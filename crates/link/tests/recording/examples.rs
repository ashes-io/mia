//! Makes examples of a type from nothing but the way in which serde reads it. They go on until
//! every variant of every enum in it has been there, so whatever is added to a type is in its
//! examples by itself.

use std::{
    any::type_name,
    collections::{BTreeMap, BTreeSet},
    mem,
};

use mia_domain::{Automation, Prompt, Word};
use serde::{
    Deserializer, Serialize,
    de::{
        DeserializeOwned, DeserializeSeed, EnumAccess, Error as _, IntoDeserializer as _,
        MapAccess, SeqAccess, VariantAccess, Visitor, value::Error,
    },
};
use serde_json::{Value, json};

/// Each variant is in at least one of them, and there are about as few as that takes.
pub fn examples<T: DeserializeOwned + Serialize>() -> Vec<Value> {
    let mut maker = Maker::default();
    let mut examples = Vec::new();
    loop {
        let shown = maker.shown.clone();
        maker.has_more = false;
        match T::deserialize(&mut maker) {
            Ok(example) => examples.push(serde_json::to_value(example).unwrap()),
            // Many types are a text or a number of a certain form. Whatever was tried last is not
            // of that form, and is not tried there again.
            Err(_) => {
                maker.shown = shown;
                maker.unfit.insert(maker.tried.clone());
                continue;
            }
        }
        if !maker.has_more {
            return examples;
        }
    }
}

#[derive(Default)]
struct Maker {
    /// For which field the value is that is made now.
    place: String,
    /// How many ways of each choice have been in examples, with all that is in them.
    shown: BTreeMap<String, usize>,
    unfit: BTreeSet<(String, usize)>,
    tried: (String, usize),
    /// Whether the value that is made now would be another one the next time.
    has_more: bool,
}

impl Maker {
    /// Makes something in the first way that has not been in an example yet, or else in the way
    /// `rest`.
    fn choose<T>(
        &mut self,
        choice: String,
        ways: usize,
        rest: usize,
        make: impl FnOnce(&mut Self, usize) -> Result<T, Error>,
    ) -> Result<T, Error> {
        let shown = self.shown.get(&choice).copied().unwrap_or(0);
        let has_more = mem::take(&mut self.has_more);
        let way = (shown < ways).then_some(shown);
        let made = make(self, way.unwrap_or(rest))?;
        if let Some(way) = way
            && !self.has_more
        {
            self.shown.insert(choice, way + 1);
            self.has_more = way + 1 < ways;
        }
        self.has_more |= has_more;
        Ok(made)
    }

    fn at<T>(&mut self, place: String, make: impl FnOnce(&mut Self) -> T) -> T {
        let around = mem::replace(&mut self.place, place);
        let made = make(self);
        self.place = around;
        made
    }

    fn may_fit(&self, tried: usize) -> bool {
        !self.unfit.contains(&(self.place.clone(), tried))
    }

    /// Something that has no parts.
    fn leaf<'de, V: Visitor<'de>>(&mut self, visitor: V) -> Result<V::Value, Error> {
        let leaves = [
            json!("a"),
            json!(1),
            json!("00000000-0000-4000-8000-000000000001"),
            json!("2027-01-01T00:00:00Z"),
            json!("PT1M"),
            json!("2027-01-01"),
            json!("0 9 * * 1"),
            json!("iVBORw0KGgo="),
        ];
        let leaf = (0..leaves.len()).find(|it| self.may_fit(*it));
        let leaf = leaf.unwrap_or_else(|| panic!("nothing fits {}", self.place));
        self.tried = (self.place.clone(), leaf);
        take(&leaves[leaf], visitor)
    }

    /// serde does not tell which fields a struct has that takes in those of another one.
    fn flat(&mut self, visitor: &str) -> Option<Result<Value, Error>> {
        let mut flat = |of: &str, make: fn(&mut Self) -> Result<Value, Error>| {
            visitor.contains(of).then(|| make(self))
        };
        flat("::Automation>", |it| {
            Ok(json!(Automation {
                id: it.part("id")?,
                space: it.part("space")?,
                plan: it.part("plan")?,
                planned_by: it.part("planned_by")?,
                paused: it.part("paused")?,
                settled: it.part("settled")?,
                seen: it.part("seen")?,
                run: it.part("run")?,
                setback: it.part("setback")?,
            }))
        })
        .or_else(|| {
            flat("::Prompt>", |it| {
                Ok(json!(Prompt {
                    id: it.part("id")?,
                    words: it.part("words")?,
                    state: it.part("state")?,
                    chain: it.part("chain")?,
                    post: it.part("post")?,
                }))
            })
        })
        .or_else(|| {
            flat("::Word>", |it| {
                Ok(json!(Word {
                    to: it.part("to")?,
                    words: it.part("words")?,
                    at: it.part("at")?,
                }))
            })
        })
    }

    fn part<T: DeserializeOwned>(&mut self, name: &str) -> Result<T, Error> {
        self.at(format!("{}.{name}", self.place), |it| T::deserialize(it))
    }
}

fn take<'de, V: Visitor<'de>>(value: &Value, visitor: V) -> Result<V::Value, Error> {
    value
        .clone()
        .deserialize_any(visitor)
        .map_err(Error::custom)
}

macro_rules! leaves {
    ($($kind:ident)*) => {$(
        fn $kind<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
            self.leaf(visitor)
        }
    )*};
}

impl<'de> Deserializer<'de> for &mut Maker {
    type Error = Error;

    leaves! {
        deserialize_i8 deserialize_i16 deserialize_i32 deserialize_i64
        deserialize_u8 deserialize_u16 deserialize_u32 deserialize_u64
        deserialize_f32 deserialize_f64 deserialize_char deserialize_str deserialize_string
        deserialize_bytes deserialize_byte_buf deserialize_identifier
    }

    /// This is for whoever finds out from the value what it is.
    fn deserialize_any<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        let values = [json!("a"), json!(true), json!(0.5), json!([1])];
        let fitting: Vec<_> = (0..values.len()).filter(|it| self.may_fit(*it)).collect();
        self.choose(self.place.clone(), fitting.len(), 0, |it, way| {
            it.tried = (it.place.clone(), fitting[way]);
            take(&values[fitting[way]], visitor)
        })
    }

    fn deserialize_bool<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        self.choose(self.place.clone(), 2, 1, |_, way| {
            visitor.visit_bool(way == 0)
        })
    }

    fn deserialize_option<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        self.choose(self.place.clone(), 2, 1, |it, way| match way {
            0 => it.at(format!("{}?", it.place), |it| visitor.visit_some(it)),
            _ => visitor.visit_none(),
        })
    }

    fn deserialize_seq<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        self.choose(self.place.clone(), 2, 1, |maker, way| {
            visitor.visit_seq(Entries {
                maker,
                left: 0..1 - way,
            })
        })
    }

    fn deserialize_tuple<V: Visitor<'de>>(
        self,
        length: usize,
        visitor: V,
    ) -> Result<V::Value, Error> {
        visitor.visit_seq(Entries {
            maker: self,
            left: 0..length,
        })
    }

    fn deserialize_tuple_struct<V: Visitor<'de>>(
        self,
        _: &'static str,
        length: usize,
        visitor: V,
    ) -> Result<V::Value, Error> {
        self.at(type_name::<V>().into(), |it| {
            it.deserialize_tuple(length, visitor)
        })
    }

    fn deserialize_map<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        let of = type_name::<V>();
        if let Some(flat) = self.at(of.into(), |it| it.flat(of)) {
            return take(&flat?, visitor);
        }
        self.choose(self.place.clone(), 2, 1, |maker, way| {
            visitor.visit_map(Entries {
                maker,
                left: 0..1 - way,
            })
        })
    }

    fn deserialize_struct<V: Visitor<'de>>(
        self,
        _: &'static str,
        fields: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, Error> {
        self.at(type_name::<V>().into(), |maker| {
            visitor.visit_map(Fields {
                maker,
                left: fields,
            })
        })
    }

    fn deserialize_enum<V: Visitor<'de>>(
        self,
        _: &'static str,
        variants: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, Error> {
        let of = type_name::<V>();
        self.choose(of.into(), variants.len(), 0, |it, way| {
            let name = variants[way];
            it.at(format!("{of}::{name}"), |maker| {
                visitor.visit_enum(Variant { maker, name })
            })
        })
    }

    fn deserialize_newtype_struct<V: Visitor<'de>>(
        self,
        _: &'static str,
        visitor: V,
    ) -> Result<V::Value, Error> {
        visitor.visit_newtype_struct(self)
    }

    fn deserialize_unit<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        visitor.visit_unit()
    }

    fn deserialize_unit_struct<V: Visitor<'de>>(
        self,
        _: &'static str,
        visitor: V,
    ) -> Result<V::Value, Error> {
        visitor.visit_unit()
    }

    fn deserialize_ignored_any<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        visitor.visit_unit()
    }
}

/// What is in a list, a tuple or a map.
struct Entries<'a> {
    maker: &'a mut Maker,
    left: std::ops::Range<usize>,
}

impl<'de> SeqAccess<'de> for Entries<'_> {
    type Error = Error;

    fn next_element_seed<S: DeserializeSeed<'de>>(
        &mut self,
        seed: S,
    ) -> Result<Option<S::Value>, Error> {
        let Some(nth) = self.left.next() else {
            return Ok(None);
        };
        let place = format!("{}.{nth}", self.maker.place);
        self.maker.at(place, |it| seed.deserialize(it)).map(Some)
    }
}

impl<'de> MapAccess<'de> for Entries<'_> {
    type Error = Error;

    fn next_key_seed<S: DeserializeSeed<'de>>(
        &mut self,
        seed: S,
    ) -> Result<Option<S::Value>, Error> {
        self.next_element_seed(seed)
    }

    fn next_value_seed<S: DeserializeSeed<'de>>(&mut self, seed: S) -> Result<S::Value, Error> {
        let place = format!("{}.value", self.maker.place);
        self.maker.at(place, |it| seed.deserialize(it))
    }
}

struct Fields<'a> {
    maker: &'a mut Maker,
    left: &'static [&'static str],
}

impl<'de> MapAccess<'de> for Fields<'_> {
    type Error = Error;

    fn next_key_seed<S: DeserializeSeed<'de>>(
        &mut self,
        seed: S,
    ) -> Result<Option<S::Value>, Error> {
        let name = self.left.first();
        name.map(|name| seed.deserialize(name.into_deserializer()))
            .transpose()
    }

    fn next_value_seed<S: DeserializeSeed<'de>>(&mut self, seed: S) -> Result<S::Value, Error> {
        let place = format!("{}.{}", self.maker.place, self.left[0]);
        self.left = &self.left[1..];
        self.maker.at(place, |it| seed.deserialize(it))
    }
}

struct Variant<'a> {
    maker: &'a mut Maker,
    name: &'static str,
}

impl<'de> EnumAccess<'de> for Variant<'_> {
    type Error = Error;
    type Variant = Self;

    fn variant_seed<S: DeserializeSeed<'de>>(self, seed: S) -> Result<(S::Value, Self), Error> {
        Ok((seed.deserialize(self.name.into_deserializer())?, self))
    }
}

impl<'de> VariantAccess<'de> for Variant<'_> {
    type Error = Error;

    fn unit_variant(self) -> Result<(), Error> {
        Ok(())
    }

    fn newtype_variant_seed<S: DeserializeSeed<'de>>(self, seed: S) -> Result<S::Value, Error> {
        seed.deserialize(self.maker)
    }

    fn tuple_variant<V: Visitor<'de>>(self, length: usize, visitor: V) -> Result<V::Value, Error> {
        self.maker.deserialize_tuple(length, visitor)
    }

    fn struct_variant<V: Visitor<'de>>(
        self,
        fields: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, Error> {
        visitor.visit_map(Fields {
            maker: self.maker,
            left: fields,
        })
    }
}
