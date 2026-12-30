//! Effect and transition registry. An effect is one WGSL file whose leading `/*{json}*/` comment
//! describes its parameters. The same generated shader runs in the exporter (wgpu) and in the live
//! preview (WebGPU). Files dropped into `<library>/effects` extend or override the built-ins.

use crate::error::{Error, Result};
use crate::timeline::{Us, Value};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

include!(concat!(env!("OUT_DIR"), "/builtin.rs"));

pub const PRELUDE: &str = include_str!("../../effects/base/prelude.wgsl");
pub const LAYER: &str = include_str!("../../effects/base/layer.wgsl");
pub const BLEND: &str = include_str!("../../effects/base/blend.wgsl");
pub const COPY: &str = include_str!("../../effects/base/copy.wgsl");
pub const OUT_Y: &str = include_str!("../../effects/base/out_y.wgsl");
pub const OUT_UV: &str = include_str!("../../effects/base/out_uv.wgsl");

pub const PARAM_SLOTS: usize = 32;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EffectSpec {
    pub id: String,
    pub name: String,
    pub category: String,
    #[serde(rename = "type")]
    pub ty: String,
    #[serde(default = "one")]
    pub passes: u32,
    #[serde(default)]
    pub hint: String,
    #[serde(default)]
    pub params: Vec<ParamSpec>,
    /// Complete shader source, including prelude and parameter accessors.
    #[serde(default)]
    pub wgsl: String,
    #[serde(default)]
    pub custom: bool,
}

fn one() -> u32 {
    1
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ParamSpec {
    pub id: String,
    pub name: String,
    #[serde(rename = "type")]
    pub ty: ParamType,
    pub default: Value,
    #[serde(default)]
    pub min: f64,
    #[serde(default)]
    pub max: f64,
    #[serde(default)]
    pub step: f64,
    #[serde(default)]
    pub unit: String,
    #[serde(default)]
    pub options: Vec<String>,
    /// First uniform slot, assigned on load.
    #[serde(default)]
    pub slot: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ParamType {
    Number,
    Color,
    Bool,
    Choice,
}

#[derive(Debug, Default)]
pub struct Registry {
    pub specs: BTreeMap<String, EffectSpec>,
}

fn parse(text: &str) -> Result<EffectSpec> {
    let bad = |m: &str| Error::Invalid(format!("effect file: {m}"));
    let rest = text.trim_start().strip_prefix("/*").ok_or_else(|| bad("missing /*{…}*/ header"))?;
    let (head, body) = rest.split_once("*/").ok_or_else(|| bad("unterminated header"))?;
    let mut s: EffectSpec = serde_json::from_str(head)?;
    let ident = |i: &str| !i.is_empty() && i.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    if !ident(&s.id) || s.params.iter().any(|p| !ident(&p.id)) {
        return Err(bad("ids may only contain letters, digits and _"));
    }
    s.passes = s.passes.clamp(1, 12);
    let mut slot = 0usize;
    let mut access = String::new();
    for p in &mut s.params {
        if p.ty == ParamType::Color {
            slot = slot.div_ceil(4) * 4;
            access += &format!("fn p_{}() -> vec4f {{ return u.p[{}]; }}\n", p.id, slot / 4);
            p.slot = slot;
            slot += 4;
        } else {
            access += &format!("fn p_{}() -> f32 {{ return u.p[{}][{}]; }}\n", p.id, slot / 4, slot % 4);
            p.slot = slot;
            slot += 1;
        }
    }
    if slot > PARAM_SLOTS {
        return Err(bad("too many parameters"));
    }
    s.wgsl = format!("{PRELUDE}\n{access}\n{}\n@fragment fn fs(v: V) -> @location(0) vec4f {{ return clamp(fx(v.uv), vec4f(0.0), vec4f(1.0)); }}\n", body.trim());
    Ok(s)
}

impl Registry {
    pub fn load(user_dir: &Path) -> Registry {
        let mut specs = BTreeMap::new();
        for text in BUILTIN {
            let s = parse(text).expect("built-in effects are valid");
            specs.insert(s.id.clone(), s);
        }
        for f in std::fs::read_dir(user_dir).into_iter().flatten().flatten() {
            if f.path().extension().is_none_or(|e| e != "wgsl") {
                continue;
            }
            let loaded = std::fs::read_to_string(f.path()).map_err(Error::from).and_then(|t| parse(&t)).and_then(|s| {
                validate_wgsl(&s.wgsl)?;
                Ok(s)
            });
            match loaded {
                Ok(mut s) => {
                    s.custom = true;
                    specs.insert(s.id.clone(), s);
                }
                Err(e) => tracing::warn!("skipping effect {}: {e}", f.path().display()),
            }
        }
        Registry { specs }
    }

    pub fn get(&self, kind: &str) -> Option<&EffectSpec> {
        self.specs.get(kind)
    }

    pub fn check(&self, kind: &str, transition: bool, params: &BTreeMap<String, Value>) -> Result<()> {
        let ty = if transition { "transition" } else { "effect" };
        let Some(s) = self.specs.get(kind).filter(|s| s.ty == ty) else {
            let known: Vec<_> = self.specs.values().filter(|s| s.ty == ty).map(|s| s.id.as_str()).collect();
            return Err(Error::Invalid(format!("unknown {ty} \"{kind}\"; available: {}", known.join(", "))));
        };
        for (k, v) in params {
            let Some(p) = s.params.iter().find(|p| p.id == *k) else {
                let known: Vec<_> = s.params.iter().map(|p| p.id.as_str()).collect();
                return Err(Error::Invalid(format!("{kind} has no parameter \"{k}\"; available: {}", known.join(", "))));
            };
            let ok = match (p.ty, v) {
                (ParamType::Number, Value::Num(n)) => n.is_finite(),
                (ParamType::Number, Value::Keyed { .. }) => true,
                (ParamType::Bool, Value::Bool(_)) => true,
                (ParamType::Color, Value::Str(c)) => parse_color(c).is_some(),
                (ParamType::Choice, Value::Str(c)) => p.options.contains(c),
                _ => false,
            };
            if !ok {
                return Err(Error::Invalid(format!("{kind}.{k}: invalid value for a {:?} parameter {}", p.ty, p.options.join("/"))));
            }
        }
        Ok(())
    }
}

/// Packs parameter values at clip time `t` into the uniform array.
pub fn pack(spec: &EffectSpec, params: &BTreeMap<String, Value>, t: Us) -> [f32; PARAM_SLOTS] {
    let mut out = [0f32; PARAM_SLOTS];
    for p in &spec.params {
        let v = params.get(&p.id).unwrap_or(&p.default);
        match p.ty {
            ParamType::Color => {
                let c = match v {
                    Value::Str(s) => parse_color(s),
                    _ => None,
                }
                .unwrap_or([0.0, 0.0, 0.0, 1.0]);
                out[p.slot..p.slot + 4].copy_from_slice(&c);
            }
            ParamType::Choice => {
                out[p.slot] = match v {
                    Value::Str(s) => p.options.iter().position(|o| o == s).unwrap_or(0) as f32,
                    _ => 0.0,
                }
            }
            _ => out[p.slot] = v.num(t).unwrap_or(0.0).clamp(if p.max > p.min { p.min } else { f64::MIN }, if p.max > p.min { p.max } else { f64::MAX }) as f32,
        }
    }
    out
}

/// `#rgb`, `#rrggbb` or `#rrggbbaa` as straight RGBA.
pub fn parse_color(s: &str) -> Option<[f32; 4]> {
    let h = s.strip_prefix('#')?;
    if !h.is_ascii() {
        return None;
    }
    let full = match h.len() {
        3 => h.chars().flat_map(|c| [c, c]).collect::<String>() + "ff",
        6 => format!("{h}ff"),
        8 => h.to_string(),
        _ => return None,
    };
    let v = u32::from_str_radix(&full, 16).ok()?;
    Some([(v >> 24) as u8, (v >> 16) as u8, (v >> 8) as u8, v as u8].map(|b| b as f32 / 255.0))
}

pub fn validate_wgsl(src: &str) -> Result<()> {
    let module = wgpu::naga::front::wgsl::parse_str(src).map_err(|e| Error::Render(e.emit_to_string(src)))?;
    wgpu::naga::valid::Validator::new(wgpu::naga::valid::ValidationFlags::all(), wgpu::naga::valid::Capabilities::empty())
        .validate(&module)
        .map_err(|e| Error::Render(format!("{e:?}")))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_builtin_shaders_compile() {
        let r = Registry::load(Path::new("does-not-exist"));
        assert!(r.specs.len() >= 40);
        for s in r.specs.values() {
            validate_wgsl(&s.wgsl).unwrap_or_else(|e| panic!("{}: {e}", s.id));
        }
        for b in [LAYER, BLEND, COPY, OUT_Y, OUT_UV] {
            validate_wgsl(&format!("{PRELUDE}\n{b}")).unwrap();
        }
    }

    #[test]
    fn params_are_checked_and_packed() {
        let r = Registry::load(Path::new("does-not-exist"));
        let mut p = BTreeMap::new();
        p.insert("radius".to_string(), Value::Num(10.0));
        r.check("blur", false, &p).unwrap();
        assert!(r.check("blur", true, &p).is_err());
        p.insert("bogus".into(), Value::Num(1.0));
        assert!(r.check("blur", false, &p).is_err());
        let g = pack(r.get("glow").unwrap(), &BTreeMap::new(), 0);
        assert_eq!(g[0], 40.0);
        assert_eq!(&g[4..8], &[1.0; 4]);
    }
}
