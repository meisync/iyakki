//! The patch check of the layer versions (F-UPD-33, docs/development/LAYER-VERSIONS-PLAN.md section 2.2).
//!
//! A patch or a `push-apps` carries the record of the layer it brings and the record it was built against (the one it replaces).
//! [`check_patch`] compares them with what the device holds, before anything is written. Three answers:
//!
//! * `Refuse`: the base record is not the one on the device (version, commit or sha256, each named), the layer is unknown, or a
//!   `requires` is not met by the other layers once the new record is in. An override never changes this.
//! * `Ask`: a different profile or tree (it may not boot), or a device or patch that cannot say what it was built from. A developer
//!   computer with the shell scope answers by sending `override_reason`; the answer becomes `Overridden` and is audited by the caller.
//! * `Ok`.
//!
//! Pure logic over [`crate::layerrecord`]: std, serde only.

use serde::{Deserialize, Serialize};

use crate::layerrecord::{requires_mismatches, tree_profile_mismatch, LayerFile, LayerRecord, PreviousRecord, Via};

/// What a patch says about itself: the new record, the record it replaces, and (when a developer computer overrides a question) why.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct PatchClaim {
    pub record: LayerRecord,
    /// The record this patch was built against (the layer it replaces, as the build host saw it).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<PreviousRecord>,
    /// Why a question of the device is answered yes. Only a computer with the shell scope may send it; the device checks that.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub override_reason: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    Ok,
    /// The patch does not fit: one sentence per field that differs.
    Refuse(Vec<String>),
    /// It may not work: the questions in words.
    Ask(Vec<String>),
    /// The questions were answered yes by a computer allowed to; the reason is kept for the history.
    Overridden { asked: Vec<String>, reason: String },
}

impl Verdict {
    /// The sentence a refusal or a question shows the person, or `None` when the patch may go ahead.
    pub fn blocked(&self) -> Option<String> {
        match self {
            Verdict::Ok | Verdict::Overridden { .. } => None,
            Verdict::Refuse(w) => Some(format!("refused, the patch does not fit this system: {}", w.join("; "))),
            Verdict::Ask(w) => Some(format!("{}. Send it again with an override reason from a developer computer with the shell scope if you mean it", w.join("; "))),
        }
    }
}

fn with_replaced(installed: &LayerFile, new: &LayerRecord) -> LayerFile {
    let mut f = installed.clone();
    match f.layers.iter_mut().find(|l| l.layer == new.layer) {
        Some(slot) => *slot = new.clone(),
        None => f.layers.push(new.clone()),
    }
    f
}

fn base_differences(b: &PreviousRecord, cur: &LayerRecord, name: &str) -> Vec<String> {
    let mut out = Vec::new();
    if b.version != cur.version {
        out.push(format!("the base record differs in the field version: the patch was built against {name} {} and the device has {}", b.version, cur.version));
    }
    if b.commit != cur.commit_full && !(b.commit.len() >= 7 && cur.commit_full.starts_with(&b.commit)) {
        let short = |c: &str| c.chars().take(7).collect::<String>();
        out.push(format!("the base record differs in the field commit: the patch was built against {name} at commit {} and the device has commit {}", short(&b.commit), short(&cur.commit_full)));
    }
    if b.sha256 != cur.sha256 {
        out.push(format!("the base record differs in the field sha256: the {name} layer on the device is not the files the patch was built against ({} against {})", b.sha256.chars().take(12).collect::<String>(), cur.sha256.chars().take(12).collect::<String>()));
    }
    out
}

/// Check a patch's claim against the records the device holds (`None`: the device keeps no record).
pub fn check_patch(installed: Option<&LayerFile>, claim: &PatchClaim) -> Verdict {
    check_patch_with_image(installed, None, claim)
}

/// [`check_patch`] when the records in force (`installed`) differ from the image's own (`image`): a patch built against either is accepted.
pub fn check_patch_with_image(installed: Option<&LayerFile>, image: Option<&LayerFile>, claim: &PatchClaim) -> Verdict {
    let mut refuse: Vec<String> = Vec::new();
    let mut ask: Vec<String> = Vec::new();
    let Some(installed) = installed else {
        ask.push("this device keeps no layer record (/etc/iyakki/layers.json), so the record the patch was built against cannot be checked".into());
        return finish(refuse, ask, claim);
    };
    let name = &claim.record.layer;
    let Some(cur) = installed.layers.iter().find(|l| l.layer == *name) else {
        let have: Vec<&str> = installed.layers.iter().map(|l| l.layer.as_str()).collect();
        refuse.push(format!("this device has no layer called {name} (it has {})", have.join(", ")));
        return finish(refuse, ask, claim);
    };
    match &claim.base {
        None => ask.push(format!("the patch does not say which record it was built against, so the {name} layer on the device cannot be matched to it")),
        Some(b) => {
            // a patch is built against the image it will be pushed onto or against a record an earlier patch left: either one is a match
            let image_rec = image.and_then(|f| f.layers.iter().find(|l| l.layer == *name));
            let candidates: Vec<&LayerRecord> = std::iter::once(cur).chain(image_rec).collect();
            if !candidates.iter().any(|c| base_differences(b, c, name).is_empty()) {
                // named against the record the build saw: the image's, when the current one was made by a patch
                let primary = if cur.via == Via::Image { cur } else { image_rec.unwrap_or(cur) };
                refuse.extend(base_differences(b, primary, name));
            }
        }
    }
    let after = with_replaced(installed, &claim.record);
    // a requirement that was already unmet before the patch is not the patch's fault, but it is still said: the new set must fit
    refuse.extend(requires_mismatches(&after));
    if let Some(w) = tree_profile_mismatch(&after) {
        ask.push(format!("different profile or tree: {w}; this may not boot"));
    }
    finish(refuse, ask, claim)
}

fn finish(refuse: Vec<String>, ask: Vec<String>, claim: &PatchClaim) -> Verdict {
    if !refuse.is_empty() {
        return Verdict::Refuse(refuse);
    }
    if ask.is_empty() {
        return Verdict::Ok;
    }
    match claim.override_reason.as_deref().map(str::trim).filter(|r| !r.is_empty()) {
        Some(reason) => Verdict::Overridden { asked: ask, reason: reason.to_string() },
        None => Verdict::Ask(ask),
    }
}

/// The record set after the patch is applied: the layer's record replaced, `via` naming the patch, `previous` naming what it replaced.
pub fn apply_claim(installed: &LayerFile, claim: &PatchClaim, patch_name: &str) -> LayerFile {
    let mut rec = claim.record.clone();
    rec.via = Via::Patch { name: patch_name.to_string() };
    rec.previous = installed.layers.iter().find(|l| l.layer == rec.layer).map(|l| PreviousRecord { version: l.version.clone(), commit: l.commit_full.clone(), sha256: l.sha256.clone() });
    with_replaced(installed, &rec)
}

#[cfg(test)]
#[path = "layerpatch_tests.rs"]
mod tests;
