//! Optional 100% local semantic search by vector embeddings.
//!
//! Supports three pure-Rust local backends (never sends any data off-device):
//! 1. **Local ONNX model** (`.onnx` sentence-embedding model via `tract-onnx`,
//!    paired with `tokenizer.json` or `vocab.txt` next to the model file).
//! 2. **Local GGUF model** (`.gguf` embedding table + `tokenizer.ggml.tokens`
//!    decoded directly from GGUF v2/v3 files without native C++ toolchains).
//! 3. **Built-in local concept & subword embedder** (zero downloads; combines
//!    bilingual FR/EN semantic concept projections, stems, and character n-grams
//!    into a 256-dim normalized vector).

use std::collections::HashMap;
use std::fs::File;
use std::io::{self, BufRead, BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use parking_lot::RwLock;
use serde_json::Value;
use tract_onnx::prelude::*;

use crate::text::{arabic_light_stem, fold};

const MAGIC: &[u8; 8] = b"ANYSEM01";
const BUILTIN_DIM: usize = 256;
const MAX_INDEX_TEXT_CHARS: usize = 2400;
const MAX_SEQ_LEN: usize = 128;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SemanticBackendKind {
    Builtin,
    Onnx,
    Gguf,
}

impl SemanticBackendKind {
    pub fn label(&self) -> &'static str {
        match self {
            SemanticBackendKind::Builtin => "Intégré (local, sans modèle externe)",
            SemanticBackendKind::Onnx => "ONNX local (tract-onnx)",
            SemanticBackendKind::Gguf => "GGUF local (table d'embeddings)",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SemanticStatus {
    pub enabled: bool,
    pub backend: SemanticBackendKind,
    pub dimension: usize,
    pub vectors: usize,
    pub model_path: Option<String>,
    pub model_error: Option<String>,
}

/// Pure-Rust WordPiece / BPE vocabulary for local ONNX & GGUF models.
struct SimpleTokenizer {
    vocab: HashMap<String, i64>,
    cls_id: i64,
    sep_id: i64,
    unk_id: i64,
    pad_id: i64,
    lowercase: bool,
}

impl SimpleTokenizer {
    fn from_dir(model_path: &Path) -> Result<Self, String> {
        let dir = model_path.parent().unwrap_or_else(|| Path::new("."));
        let tok_json = dir.join("tokenizer.json");
        if tok_json.is_file() {
            if let Ok(tok) = Self::from_tokenizer_json(&tok_json) {
                return Ok(tok);
            }
        }
        let vocab_txt = dir.join("vocab.txt");
        if vocab_txt.is_file() {
            return Self::from_vocab_txt(&vocab_txt);
        }
        Err(format!(
            "Aucun fichier tokenizer.json ou vocab.txt trouvé dans {}",
            dir.display()
        ))
    }

    fn from_tokenizer_json(path: &Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
        let root: Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
        let raw_vocab = root
            .pointer("/model/vocab")
            .and_then(|v| v.as_object())
            .ok_or_else(|| "tokenizer.json sans /model/vocab".to_string())?;
        let mut vocab = HashMap::with_capacity(raw_vocab.len());
        for (token, id) in raw_vocab {
            if let Some(id) = id.as_i64() {
                vocab.insert(token.clone(), id);
            }
        }
        if let Some(added) = root.pointer("/added_tokens").and_then(|v| v.as_array()) {
            for item in added {
                if let (Some(content), Some(id)) = (
                    item.get("content").and_then(|c| c.as_str()),
                    item.get("id").and_then(|i| i.as_i64()),
                ) {
                    vocab.entry(content.to_string()).or_insert(id);
                }
            }
        }
        let lowercase = root
            .pointer("/normalizer/lowercase")
            .and_then(|v| v.as_bool())
            .unwrap_or(true);
        Ok(Self::finish(vocab, lowercase))
    }

    fn from_vocab_txt(path: &Path) -> Result<Self, String> {
        let file = File::open(path).map_err(|e| e.to_string())?;
        let mut vocab = HashMap::new();
        for (idx, line) in BufReader::new(file).lines().enumerate() {
            let token = line.map_err(|e| e.to_string())?;
            let token = token.trim_end_matches(['\r', '\n']);
            if !token.is_empty() {
                vocab.insert(token.to_string(), idx as i64);
            }
        }
        if vocab.is_empty() {
            return Err("vocab.txt est vide".to_string());
        }
        Ok(Self::finish(vocab, true))
    }

    fn finish(vocab: HashMap<String, i64>, lowercase: bool) -> Self {
        let lookup = |candidates: &[&str], fallback: i64| -> i64 {
            candidates
                .iter()
                .find_map(|c| vocab.get(*c).copied())
                .unwrap_or(fallback)
        };
        let cls_id = lookup(&["[CLS]", "<s>"], 101);
        let sep_id = lookup(&["[SEP]", "</s>"], 102);
        let unk_id = lookup(&["[UNK]", "<unk>"], 100);
        let pad_id = lookup(&["[PAD]", "<pad>"], 0);
        SimpleTokenizer {
            vocab,
            cls_id,
            sep_id,
            unk_id,
            pad_id,
            lowercase,
        }
    }

    fn encode(&self, text: &str, max_len: usize) -> Vec<i64> {
        let mut ids = Vec::with_capacity(max_len);
        ids.push(self.cls_id);
        let cleaned = if self.lowercase {
            fold(text)
        } else {
            text.to_string()
        };
        for word in split_tokens(&cleaned) {
            if ids.len() + 1 >= max_len {
                break;
            }
            if let Some(&id) = self.vocab.get(word) {
                ids.push(id);
                continue;
            }
            // WordPiece greedy longest-prefix split.
            let mut start = 0usize;
            let mut sub_ids = Vec::new();
            let mut matched_all = true;
            while start < word.len() {
                let mut found = None;
                let mut end = word.len();
                while end > start {
                    if !word.is_char_boundary(end) {
                        end -= 1;
                        continue;
                    }
                    let slice = if start == 0 {
                        std::borrow::Cow::Borrowed(&word[start..end])
                    } else {
                        std::borrow::Cow::Owned(format!("##{}", &word[start..end]))
                    };
                    if let Some(&id) = self.vocab.get(slice.as_ref()) {
                        found = Some((end, id));
                        break;
                    }
                    end -= 1;
                }
                match found {
                    Some((next, id)) => {
                        sub_ids.push(id);
                        start = next;
                    }
                    None => {
                        matched_all = false;
                        break;
                    }
                }
            }
            if matched_all && !sub_ids.is_empty() {
                for id in sub_ids {
                    if ids.len() + 1 >= max_len {
                        break;
                    }
                    ids.push(id);
                }
            } else {
                ids.push(self.unk_id);
            }
        }
        ids.push(self.sep_id);
        ids
    }
}

type OnnxRunnable = Arc<tract_onnx::tract_core::plan::SimplePlan<TypedFact, Box<dyn TypedOp>>>;

struct OnnxEmbedder {
    plan: OnnxRunnable,
    tokenizer: SimpleTokenizer,
    input_count: usize,
    dim: usize,
    signature: u64,
}

impl OnnxEmbedder {
    fn load(path: &Path) -> Result<Self, String> {
        let tokenizer = SimpleTokenizer::from_dir(path)?;
        let model = tract_onnx::onnx()
            .model_for_path(path)
            .map_err(|e| format!("Échec chargement ONNX: {e}"))?;
        let input_count = model.inputs.len().clamp(1, 3);
        let mut typed = model;
        let sample_len = 8usize;
        let seq_fact = i64::fact([1, sample_len]);
        for slot in 0..input_count {
            typed = typed
                .with_input_fact(slot, seq_fact.clone().into())
                .map_err(|e| format!("ONNX input {slot}: {e}"))?;
        }
        let optimized = typed
            .into_optimized()
            .map_err(|e| format!("ONNX optimize: {e}"))?;
        let plan = optimized
            .into_runnable()
            .map_err(|e| format!("ONNX runnable: {e}"))?;
        // Probe output dimensionality once on a tiny dummy input.
        let dummy = vec![tokenizer.cls_id, tokenizer.sep_id];
        let probe = run_onnx(&plan, input_count, &dummy, tokenizer.pad_id)?;
        let dim = probe.len();
        if dim == 0 {
            return Err("Le modèle ONNX a retourné un vecteur de dimension 0".into());
        }
        let signature = model_file_signature(path, dim);
        Ok(OnnxEmbedder {
            plan,
            tokenizer,
            input_count,
            dim,
            signature,
        })
    }

    fn embed(&self, text: &str) -> Result<Vec<f32>, String> {
        let mut ids = self.tokenizer.encode(text, MAX_SEQ_LEN);
        if ids.len() < 8 {
            ids.resize(8, self.tokenizer.pad_id);
        }
        let mut vec = run_onnx(&self.plan, self.input_count, &ids, self.tokenizer.pad_id)?;
        l2_normalize(&mut vec);
        Ok(vec)
    }
}

fn run_onnx(
    plan: &OnnxRunnable,
    input_count: usize,
    ids: &[i64],
    pad_id: i64,
) -> Result<Vec<f32>, String> {
    let seq = ids.len();
    let input_ids: Tensor = tract_ndarray::Array2::from_shape_vec((1, seq), ids.to_vec())
        .map_err(|e| e.to_string())?
        .into();
    let mask_vec: Vec<i64> = ids
        .iter()
        .map(|&id| if id == pad_id { 0 } else { 1 })
        .collect();
    let mut inputs = tvec!(input_ids.into());
    if input_count >= 2 {
        let mask: Tensor = tract_ndarray::Array2::from_shape_vec((1, seq), mask_vec.clone())
            .map_err(|e| e.to_string())?
            .into();
        inputs.push(mask.into());
    }
    if input_count >= 3 {
        let types: Tensor = tract_ndarray::Array2::<i64>::zeros((1, seq)).into();
        inputs.push(types.into());
    }
    let outputs = plan.run(inputs).map_err(|e| format!("ONNX exec: {e}"))?;
    let first = outputs
        .first()
        .ok_or_else(|| "ONNX sans tenseur de sortie".to_string())?;
    let view = first
        .to_plain_array_view::<f32>()
        .map_err(|e| format!("Sortie ONNX non-f32: {e}"))?;
    let shape = view.shape();
    if shape.len() == 2 && shape[0] >= 1 {
        let dim = shape[1];
        let slice = view.as_slice().ok_or("Tensor non contigu")?;
        return Ok(slice[..dim].to_vec());
    }
    if shape.len() == 3 && shape[0] >= 1 && shape[1] >= 1 {
        // Mean pooling over active tokens using attention_mask.
        let tokens = shape[1].min(seq);
        let dim = shape[2];
        let slice = view.as_slice().ok_or("Tensor non contigu")?;
        let mut pooled = vec![0.0f32; dim];
        let mut active = 0.0f32;
        for t in 0..tokens {
            if mask_vec[t] == 0 {
                continue;
            }
            active += 1.0;
            let row = &slice[t * dim..(t + 1) * dim];
            for (acc, &val) in pooled.iter_mut().zip(row) {
                *acc += val;
            }
        }
        if active > 0.0 {
            for acc in &mut pooled {
                *acc /= active;
            }
        }
        return Ok(pooled);
    }
    Err(format!("Forme de sortie ONNX inattendue: {shape:?}"))
}

/// Pure-Rust GGUF v2/v3 embedding table loader (`tokenizer.ggml.tokens` + `token_embd.weight`).
struct GgufEmbedder {
    vocab: HashMap<String, Vec<f32>>,
    dim: usize,
    signature: u64,
}

impl GgufEmbedder {
    fn load(path: &Path) -> Result<Self, String> {
        let mut file = BufReader::new(File::open(path).map_err(|e| e.to_string())?);
        let mut magic = [0u8; 4];
        file.read_exact(&mut magic).map_err(|e| e.to_string())?;
        if &magic != b"GGUF" {
            return Err("En-tête GGUF invalide".into());
        }
        let version = read_u32(&mut file)?;
        if !(2..=3).contains(&version) {
            return Err(format!("Version GGUF non supportée: {version}"));
        }
        let tensor_count = read_u64(&mut file)? as usize;
        let kv_count = read_u64(&mut file)? as usize;

        let mut tokens: Vec<String> = Vec::new();
        let mut alignment: u64 = 32;
        for _ in 0..kv_count {
            let key = read_gguf_str(&mut file)?;
            let vtype = read_u32(&mut file)?;
            if key == "general.alignment" && vtype == 4 {
                alignment = u64::from(read_u32(&mut file)?).max(1);
            } else if key == "tokenizer.ggml.tokens" && vtype == 9 {
                let elem_type = read_u32(&mut file)?;
                let len = read_u64(&mut file)? as usize;
                if elem_type == 8 {
                    tokens.reserve(len.min(200_000));
                    for _ in 0..len {
                        tokens.push(read_gguf_str(&mut file)?);
                    }
                } else {
                    for _ in 0..len {
                        skip_gguf_value(&mut file, elem_type)?;
                    }
                }
            } else {
                skip_gguf_value(&mut file, vtype)?;
            }
        }
        if tokens.is_empty() {
            return Err("GGUF sans tokenizer.ggml.tokens".into());
        }

        // Locate `token_embd.weight` (or `tok_embeddings.weight`).
        let mut target: Option<(u64, u64, u32, u64)> = None;
        for _ in 0..tensor_count {
            let name = read_gguf_str(&mut file)?;
            let n_dims = read_u32(&mut file)? as usize;
            let mut dims = [1u64; 4];
            for d in 0..n_dims.min(4) {
                dims[d] = read_u64(&mut file)?;
            }
            for _ in 4..n_dims {
                let _ = read_u64(&mut file)?;
            }
            let ggml_type = read_u32(&mut file)?;
            let offset = read_u64(&mut file)?;
            if matches!(
                name.as_str(),
                "token_embd.weight" | "tok_embeddings.weight" | "embeddings.word_embeddings.weight"
            ) && n_dims >= 2
            {
                target = Some((dims[0], dims[1], ggml_type, offset));
            }
        }

        let (dim, rows, ggml_type, rel_offset) = target
            .ok_or_else(|| "Tenseur token_embd.weight introuvable dans le GGUF".to_string())?;
        if !(ggml_type == 0 || ggml_type == 1) {
            return Err(format!(
                "Type de quantification GGUF {ggml_type} non pris en charge (F32=0 / F16=1)"
            ));
        }
        let pos = file.stream_position().map_err(|e| e.to_string())?;
        let data_start = ((pos + alignment - 1) / alignment) * alignment;
        file.seek(SeekFrom::Start(data_start + rel_offset))
            .map_err(|e| e.to_string())?;

        let dim = dim as usize;
        let row_count = (rows as usize).min(tokens.len());
        let mut vocab = HashMap::with_capacity(row_count);
        for tok in tokens.into_iter().take(row_count) {
            let mut vec = vec![0.0f32; dim];
            if ggml_type == 0 {
                for v in &mut vec {
                    *v = f32::from_le_bytes(read_exact_4(&mut file)?);
                }
            } else {
                for v in &mut vec {
                    *v = f16_to_f32(u16::from_le_bytes(read_exact_2(&mut file)?));
                }
            }
            let clean_tok = tok.trim_start_matches(['\u{2581}', '#']).to_lowercase();
            if !clean_tok.is_empty() {
                vocab.entry(clean_tok).or_insert(vec);
            }
        }
        let signature = model_file_signature(path, dim);
        Ok(GgufEmbedder {
            vocab,
            dim,
            signature,
        })
    }

    fn embed(&self, text: &str) -> Vec<f32> {
        let mut out = vec![0.0f32; self.dim];
        let mut hits = 0usize;
        let folded = fold(text);
        for tok in split_tokens(&folded) {
            if let Some(vec) = self.vocab.get(tok) {
                for (acc, &val) in out.iter_mut().zip(vec) {
                    *acc += val;
                }
                hits += 1;
            }
        }
        if hits > 0 {
            l2_normalize(&mut out);
        }
        out
    }
}

/// Built-in 100% local zero-download bilingual concept + subword embedder.
/// Combines French/English domain concept dimensions with hashed stems and
/// character 3-grams so semantically related terms align cleanly.
fn embed_builtin(text: &str) -> Vec<f32> {
    let mut vec = vec![0.0f32; BUILTIN_DIM];
    let folded = fold(text);
    let mut token_count = 0usize;
    let tokens: Vec<&str> = split_tokens(&folded).collect();
    let mut stems: Vec<&str> = Vec::with_capacity(tokens.len());
    for &tok in &tokens {
        if tok.len() < 2 {
            continue;
        }
        token_count += 1;
        // Word + prefix/Arabic light stem projections.
        add_hashed(&mut vec, tok.as_bytes(), 1.25);
        let stem = stem_any(tok);
        stems.push(stem);
        add_hashed(&mut vec, stem.as_bytes(), 1.15);

        // Character 3-grams (char-based so multi-byte Arabic works cleanly too).
        let chars: Vec<char> = tok.chars().collect();
        if chars.len() >= 3 {
            let mut gram_buf = [0u8; 16];
            for win in chars.windows(3) {
                let mut pos = 0;
                for &ch in win {
                    pos += ch.encode_utf8(&mut gram_buf[pos..]).len();
                }
                add_hashed(&mut vec, &gram_buf[..pos], 0.35);
            }
        }
    }

    // Concept clusters bridge synonyms and real-world vocabulary (FR + EN + AR).
    const CONCEPTS: &[&[&str]] = &[
        &[
            "facture",
            "factures",
            "invoice",
            "invoices",
            "billing",
            "quittance",
            "recu",
            "paiement",
            "reglement",
            "montant",
            "ttc",
            "ht",
            "tva",
            "echeance",
            "acompte",
            "avoir",
            "devis",
            "فاتوره",
            "فواتير",
            "ايصال",
            "دفع",
            "تسديد",
            "مبلغ",
            "مستحق",
            "ضريبه",
        ],
        &[
            "electricite",
            "electrique",
            "electricity",
            "edf",
            "engie",
            "enedis",
            "kwh",
            "kilowatt",
            "energie",
            "energy",
            "consommation",
            "releve",
            "compteur",
            "puissance",
            "abonnement",
            "tarif",
            "watt",
            "gaz",
            "eau",
            "كهرباء",
            "طاقه",
            "عداد",
            "استهلاك",
            "كيلوواط",
            "ماء",
            "غاز",
            "اشتراك",
        ],
        &[
            "impot",
            "impots",
            "tax",
            "taxes",
            "fiscal",
            "fiscale",
            "dgfip",
            "declaration",
            "avis",
            "imposition",
            "prelevement",
            "revenu",
            "tresor",
            "urssaf",
            "cotisation",
            "ضريبه",
            "ضرائب",
            "جبايه",
            "تصريح",
            "دخل",
            "ماليه",
            "مالي",
            "اشعار",
        ],
        &[
            "banque",
            "bancaire",
            "bank",
            "rib",
            "iban",
            "bic",
            "virement",
            "compte",
            "solde",
            "carte",
            "cb",
            "credit",
            "debit",
            "epargne",
            "livret",
            "pret",
            "emprunt",
            "بنك",
            "مصرف",
            "حساب",
            "رصيد",
            "تحويل",
            "بطاقه",
            "شيك",
            "قرض",
        ],
        &[
            "sante",
            "health",
            "medical",
            "medecin",
            "docteur",
            "ordonnance",
            "pharmacie",
            "mutuelle",
            "secu",
            "cpam",
            "ameli",
            "remboursement",
            "hopital",
            "analyse",
            "bilan",
            "consultation",
            "صحه",
            "طبيب",
            "دكتور",
            "وصفه",
            "دواء",
            "صيدليه",
            "مستشفي",
            "تحاليل",
            "فحص",
        ],
        &[
            "loyer",
            "bail",
            "logement",
            "appartement",
            "maison",
            "location",
            "proprietaire",
            "locataire",
            "charges",
            "syndic",
            "rent",
            "lease",
            "housing",
            "foncier",
            "ايجار",
            "كراء",
            "سكن",
            "شقه",
            "منزل",
            "مالك",
            "مكتري",
            "عقار",
        ],
        &[
            "salaire",
            "paie",
            "bulletin",
            "fiche",
            "travail",
            "emploi",
            "contrat",
            "cdi",
            "cdd",
            "cv",
            "resume",
            "carriere",
            "salary",
            "payroll",
            "payslip",
            "employeur",
            "راتب",
            "اجر",
            "اجره",
            "عمل",
            "توظيف",
            "سيره",
            "ذاتيه",
            "عقد",
            "موظف",
        ],
        &[
            "voyage",
            "billet",
            "train",
            "sncf",
            "avion",
            "vol",
            "flight",
            "hotel",
            "reservation",
            "booking",
            "itineraire",
            "embarquement",
            "passeport",
            "visa",
            "سفر",
            "تذكره",
            "قطار",
            "طيران",
            "طائره",
            "رحله",
            "فندق",
            "حجز",
            "جواز",
        ],
        &[
            "assurance",
            "insurance",
            "sinistre",
            "attestation",
            "police",
            "garantie",
            "auto",
            "voiture",
            "vehicule",
            "carte",
            "grise",
            "permis",
            "controle",
            "تامين",
            "ضمان",
            "شهاده",
            "سياره",
            "مركبه",
            "رخصه",
            "حادث",
        ],
        &[
            "photo",
            "image",
            "capture",
            "screenshot",
            "picture",
            "camera",
            "vacances",
            "souvenir",
            "portrait",
            "album",
            "scan",
            "صوره",
            "صور",
            "لقطه",
            "شاشه",
            "البوم",
            "مسح",
        ],
        &[
            "code",
            "source",
            "programme",
            "script",
            "projet",
            "rust",
            "python",
            "git",
            "compilateur",
            "debug",
            "api",
            "serveur",
            "base",
            "donnees",
            "sql",
            "برمجه",
            "كود",
            "برنامج",
            "مشروع",
            "خادم",
            "بيانات",
        ],
        &[
            "reunion",
            "meeting",
            "notes",
            "compte",
            "rendu",
            "presentation",
            "rapport",
            "report",
            "synthese",
            "summary",
            "etude",
            "analyse",
            "budget",
            "تقرير",
            "محضر",
            "اجتماع",
            "ملخص",
            "دراسه",
            "تحليل",
            "ميزانيه",
            "عرض",
        ],
        &[
            "document",
            "officiel",
            "administratif",
            "identite",
            "lettre",
            "courrier",
            "demande",
            "decision",
            "accord",
            "وثيقه",
            "وثائق",
            "مستند",
            "رساله",
            "طلب",
            "قرار",
            "اتفاقيه",
            "وكاله",
            "هويه",
        ],
    ];

    for (cluster_idx, words) in CONCEPTS.iter().enumerate() {
        let mut hits = 0usize;
        for (&tok, &stem) in tokens.iter().zip(stems.iter()) {
            if words.contains(&tok) || words.contains(&stem) {
                hits += 1;
            }
        }
        if hits > 0 {
            // Project matched concept onto deterministic concept dimensions so
            // querying "facture electricite" strongly aligns with a PDF named
            // EDF_2026_03.pdf containing "releve de consommation".
            let dim_a = (cluster_idx * 17 + 7) % BUILTIN_DIM;
            let dim_b = (cluster_idx * 31 + 19) % BUILTIN_DIM;
            let dim_c = (cluster_idx * 47 + 29) % BUILTIN_DIM;
            let boost = (hits as f32).sqrt() * 4.5;
            vec[dim_a] += boost;
            vec[dim_b] += boost * 0.9;
            vec[dim_c] += boost * 0.8;
        }
    }

    if token_count > 0 {
        l2_normalize(&mut vec);
    }
    vec
}

fn stem_any(word: &str) -> &str {
    let base = if let Some(ar) = arabic_light_stem(word) {
        ar
    } else {
        word
    };
    if base
        .chars()
        .next()
        .is_some_and(|c| ('\u{0600}'..='\u{06FF}').contains(&c))
    {
        for suffix in [
            "\u{0627}\u{062a}", // ات
            "\u{0648}\u{0646}", // ون
            "\u{064a}\u{0646}", // ين
            "\u{064a}\u{0647}", // يه
            "\u{0647}\u{0627}", // ها
            "\u{0647}\u{0645}", // هم
            "\u{0643}\u{0645}", // كم
        ] {
            if let Some(stem) = base.strip_suffix(suffix) {
                if stem.chars().count() >= 3 {
                    return stem;
                }
            }
        }
        return base;
    }
    stem_fr_en(base)
}

fn stem_fr_en(word: &str) -> &str {
    for suffix in [
        "ations", "ation", "ements", "ement", "isses", "issant", "iques", "ique", "eurs", "eur",
        "euse", "aux", "ies", "ing", "tion", "ment", "ness", "ers", "es", "s",
    ] {
        if word.len() > suffix.len() + 3 && word.ends_with(suffix) {
            let cut = word.len() - suffix.len();
            if word.is_char_boundary(cut) {
                return &word[..cut];
            }
        }
    }
    word
}

fn add_hashed(vec: &mut [f32], bytes: &[u8], weight: f32) {
    let h1 = fnv1a(bytes);
    let h2 = fnv1a_seed(bytes, 0x9e37_79b9_7f4a_7c15);
    let dim = vec.len();
    let idx1 = (h1 as usize) % dim;
    let idx2 = (h2 as usize) % dim;
    let sign1 = if (h1 >> 63) == 0 { 1.0 } else { -1.0 };
    let sign2 = if (h2 >> 63) == 0 { 1.0 } else { -1.0 };
    vec[idx1] += sign1 * weight;
    vec[idx2] += sign2 * weight * 0.7;
}

fn split_tokens(s: &str) -> impl Iterator<Item = &str> {
    s.split(|c: char| !c.is_alphanumeric())
        .filter(|tok| !tok.is_empty())
}

fn fnv1a(bytes: &[u8]) -> u64 {
    fnv1a_seed(bytes, 0xcbf2_9ce4_8422_2325)
}

fn fnv1a_seed(bytes: &[u8], seed: u64) -> u64 {
    let mut h = seed;
    for &b in bytes {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

fn model_file_signature(path: &Path, dim: usize) -> u64 {
    let meta = std::fs::metadata(path).ok();
    let len = meta.as_ref().map_or(0, |m| m.len());
    let mut h = fnv1a(path.to_string_lossy().as_bytes());
    h ^= len.wrapping_mul(0x9e37_79b9_7f4a_7c15);
    h ^= (dim as u64) << 32;
    h
}

fn l2_normalize(vec: &mut [f32]) {
    let norm: f32 = vec.iter().map(|v| v * v).sum::<f32>().sqrt();
    if norm > 1e-8 {
        for v in vec {
            *v /= norm;
        }
    }
}

fn dot(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

enum EmbedderBackend {
    Builtin,
    Onnx(OnnxEmbedder),
    Gguf(GgufEmbedder),
}

struct SemanticState {
    enabled: bool,
    model_path: Option<String>,
    model_error: Option<String>,
    backend: EmbedderBackend,
    dim: usize,
    model_sig: u64,
    vectors: HashMap<u64, Vec<f32>>,
    dirty: bool,
}

/// Persistent vector store and local embedder.
pub struct SemanticIndex {
    path: PathBuf,
    state: RwLock<SemanticState>,
}

impl SemanticIndex {
    pub fn open(path: PathBuf, enabled: bool, model_path: &str) -> Self {
        let index = SemanticIndex {
            path,
            state: RwLock::new(SemanticState {
                enabled,
                model_path: None,
                model_error: None,
                backend: EmbedderBackend::Builtin,
                dim: BUILTIN_DIM,
                model_sig: 0x0001_0000_0000_0100,
                vectors: HashMap::new(),
                dirty: false,
            }),
        };
        index.configure(enabled, model_path);
        index.load_from_disk();
        index
    }

    pub fn configure(&self, enabled: bool, model_path: &str) {
        let trimmed = model_path.trim();
        let wanted_path = (!trimmed.is_empty()).then(|| trimmed.to_string());

        // Check whether backend configuration changed.
        {
            let guard = self.state.read();
            if guard.enabled == enabled && guard.model_path == wanted_path {
                return;
            }
        }

        let (backend, dim, model_sig, model_error) = if !enabled {
            (
                EmbedderBackend::Builtin,
                BUILTIN_DIM,
                0x0001_0000_0000_0100,
                None,
            )
        } else if let Some(ref p) = wanted_path {
            let path = Path::new(p);
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or_default()
                .to_ascii_lowercase();
            if !path.is_file() {
                (
                    EmbedderBackend::Builtin,
                    BUILTIN_DIM,
                    0x0001_0000_0000_0100,
                    Some(format!("Modèle introuvable: {p}")),
                )
            } else if ext == "gguf" {
                match GgufEmbedder::load(path) {
                    Ok(gguf) => {
                        let d = gguf.dim;
                        let sig = gguf.signature;
                        (EmbedderBackend::Gguf(gguf), d, sig, None)
                    }
                    Err(e) => (
                        EmbedderBackend::Builtin,
                        BUILTIN_DIM,
                        0x0001_0000_0000_0100,
                        Some(e),
                    ),
                }
            } else {
                match OnnxEmbedder::load(path) {
                    Ok(onnx) => {
                        let d = onnx.dim;
                        let sig = onnx.signature;
                        (EmbedderBackend::Onnx(onnx), d, sig, None)
                    }
                    Err(e) => (
                        EmbedderBackend::Builtin,
                        BUILTIN_DIM,
                        0x0001_0000_0000_0100,
                        Some(e),
                    ),
                }
            }
        } else {
            (
                EmbedderBackend::Builtin,
                BUILTIN_DIM,
                0x0001_0000_0000_0100,
                None,
            )
        };

        let mut guard = self.state.write();
        let sig_changed = guard.model_sig != model_sig || guard.dim != dim;
        guard.enabled = enabled;
        guard.model_path = wanted_path;
        guard.model_error = model_error;
        guard.backend = backend;
        guard.dim = dim;
        guard.model_sig = model_sig;
        if sig_changed {
            guard.vectors.clear();
            guard.dirty = true;
        }
    }

    pub fn is_enabled(&self) -> bool {
        self.state.read().enabled
    }

    pub fn status(&self) -> SemanticStatus {
        let guard = self.state.read();
        let backend = match &guard.backend {
            EmbedderBackend::Builtin => SemanticBackendKind::Builtin,
            EmbedderBackend::Onnx(_) => SemanticBackendKind::Onnx,
            EmbedderBackend::Gguf(_) => SemanticBackendKind::Gguf,
        };
        SemanticStatus {
            enabled: guard.enabled,
            backend,
            dimension: guard.dim,
            vectors: guard.vectors.len(),
            model_path: guard.model_path.clone(),
            model_error: guard.model_error.clone(),
        }
    }

    pub fn embed_text(&self, text: &str) -> Option<Vec<f32>> {
        let snippet: String = text.chars().take(MAX_INDEX_TEXT_CHARS).collect();
        if snippet.trim().is_empty() {
            return None;
        }
        let guard = self.state.read();
        let vec = match &guard.backend {
            EmbedderBackend::Builtin => embed_builtin(&snippet),
            EmbedderBackend::Onnx(onnx) => match onnx.embed(&snippet) {
                Ok(v) => v,
                Err(_) => return None,
            },
            EmbedderBackend::Gguf(gguf) => gguf.embed(&snippet),
        };
        if vec.iter().all(|&v| v == 0.0) {
            None
        } else {
            Some(vec)
        }
    }

    pub fn upsert(&self, id: u64, name: &str, dir: &str, text: &str) {
        if !self.is_enabled() {
            return;
        }
        let folder_leaf = Path::new(dir)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or_default();
        let combined = if text.is_empty() {
            format!("{name} {folder_leaf}")
        } else {
            let preview: String = text.chars().take(MAX_INDEX_TEXT_CHARS).collect();
            format!("{name} {folder_leaf} {preview}")
        };
        let Some(vec) = self.embed_text(&combined) else {
            return;
        };
        let mut guard = self.state.write();
        if !guard.enabled || vec.len() != guard.dim {
            return;
        }
        guard.vectors.insert(id, vec);
        guard.dirty = true;
    }

    pub fn delete(&self, id: u64) {
        let mut guard = self.state.write();
        if guard.vectors.remove(&id).is_some() {
            guard.dirty = true;
        }
    }

    pub fn clear(&self) {
        let mut guard = self.state.write();
        if !guard.vectors.is_empty() {
            guard.vectors.clear();
            guard.dirty = true;
        }
    }

    /// Top semantic matches sorted by descending cosine similarity.
    pub fn search<F>(
        &self,
        query: &str,
        limit: usize,
        min_score: f32,
        mut filter: F,
        cancel: &AtomicBool,
    ) -> Vec<(u64, f32)>
    where
        F: FnMut(u64) -> bool,
    {
        if !self.is_enabled() || query.trim().is_empty() {
            return Vec::new();
        }
        let Some(qvec) = self.embed_text(query) else {
            return Vec::new();
        };
        let guard = self.state.read();
        if qvec.len() != guard.dim || guard.vectors.is_empty() {
            return Vec::new();
        }
        let mut matches = Vec::new();
        for (&id, dvec) in &guard.vectors {
            if cancel.load(Ordering::Relaxed) {
                return Vec::new();
            }
            if dvec.len() != qvec.len() {
                continue;
            }
            let sim = dot(&qvec, dvec);
            if sim >= min_score && filter(id) {
                matches.push((id, sim));
            }
        }
        matches.sort_unstable_by(|a, b| b.1.total_cmp(&a.1));
        matches.truncate(limit);
        matches
    }

    pub fn save_if_dirty(&self) -> io::Result<()> {
        let (snapshot, dim, sig) = {
            let mut guard = self.state.write();
            if !guard.dirty {
                return Ok(());
            }
            guard.dirty = false;
            (
                guard
                    .vectors
                    .iter()
                    .map(|(&id, v)| (id, v.clone()))
                    .collect::<Vec<_>>(),
                guard.dim as u32,
                guard.model_sig,
            )
        };
        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let tmp = self.path.with_extension("bin.tmp");
        {
            let mut out = BufWriter::new(File::create(&tmp)?);
            out.write_all(MAGIC)?;
            out.write_all(&sig.to_le_bytes())?;
            out.write_all(&dim.to_le_bytes())?;
            out.write_all(&(snapshot.len() as u64).to_le_bytes())?;
            for (id, vec) in snapshot {
                out.write_all(&id.to_le_bytes())?;
                for v in vec {
                    out.write_all(&v.to_le_bytes())?;
                }
            }
            out.flush()?;
        }
        let _ = std::fs::remove_file(&self.path);
        std::fs::rename(&tmp, &self.path)
    }

    fn load_from_disk(&self) {
        let Ok(file) = File::open(&self.path) else {
            return;
        };
        let mut reader = BufReader::new(file);
        let mut magic = [0u8; 8];
        if reader.read_exact(&mut magic).is_err() || &magic != MAGIC {
            return;
        }
        let Ok(sig) = read_u64(&mut reader) else {
            return;
        };
        let Ok(dim) = read_u32(&mut reader) else {
            return;
        };
        let Ok(count) = read_u64(&mut reader) else {
            return;
        };
        let mut guard = self.state.write();
        if sig != guard.model_sig || dim as usize != guard.dim {
            return;
        }
        let mut vectors = HashMap::with_capacity((count as usize).min(200_000));
        for _ in 0..count {
            let Ok(id) = read_u64(&mut reader) else {
                break;
            };
            let mut vec = vec![0.0f32; dim as usize];
            let mut ok = true;
            for slot in &mut vec {
                match read_exact_4(&mut reader) {
                    Ok(bytes) => *slot = f32::from_le_bytes(bytes),
                    Err(_) => {
                        ok = false;
                        break;
                    }
                }
            }
            if !ok {
                break;
            }
            vectors.insert(id, vec);
        }
        guard.vectors = vectors;
        guard.dirty = false;
    }
}

pub type SharedSemantic = Arc<SemanticIndex>;

fn read_exact_2<R: Read>(r: &mut R) -> Result<[u8; 2], String> {
    let mut buf = [0u8; 2];
    r.read_exact(&mut buf).map_err(|e| e.to_string())?;
    Ok(buf)
}

fn read_exact_4<R: Read>(r: &mut R) -> Result<[u8; 4], String> {
    let mut buf = [0u8; 4];
    r.read_exact(&mut buf).map_err(|e| e.to_string())?;
    Ok(buf)
}

fn read_u32<R: Read>(r: &mut R) -> Result<u32, String> {
    Ok(u32::from_le_bytes(read_exact_4(r)?))
}

fn read_u64<R: Read>(r: &mut R) -> Result<u64, String> {
    let mut buf = [0u8; 8];
    r.read_exact(&mut buf).map_err(|e| e.to_string())?;
    Ok(u64::from_le_bytes(buf))
}

fn read_gguf_str<R: Read>(r: &mut R) -> Result<String, String> {
    let len = read_u64(r)? as usize;
    if len > (16 << 20) {
        return Err("Chaîne GGUF trop longue".into());
    }
    let mut buf = vec![0u8; len];
    r.read_exact(&mut buf).map_err(|e| e.to_string())?;
    Ok(String::from_utf8_lossy(&buf).into_owned())
}

fn skip_gguf_value<R: Read>(r: &mut R, vtype: u32) -> Result<(), String> {
    let scalar_len = match vtype {
        0 | 1 | 7 => 1,
        2 | 3 => 2,
        4 | 5 | 6 => 4,
        10 | 11 | 12 => 8,
        8 => {
            let _ = read_gguf_str(r)?;
            return Ok(());
        }
        9 => {
            let elem = read_u32(r)?;
            let count = read_u64(r)?;
            for _ in 0..count {
                skip_gguf_value(r, elem)?;
            }
            return Ok(());
        }
        other => return Err(format!("Type GGUF inconnu: {other}")),
    };
    let mut buf = [0u8; 8];
    r.read_exact(&mut buf[..scalar_len])
        .map_err(|e| e.to_string())?;
    Ok(())
}

fn f16_to_f32(bits: u16) -> f32 {
    let sign = u32::from((bits & 0x8000) >> 15);
    let exp = u32::from((bits & 0x7c00) >> 10);
    let mant = u32::from(bits & 0x03ff);
    let f_bits = if exp == 0 {
        if mant == 0 {
            sign << 31
        } else {
            let mut m = mant;
            let mut e = 127 - 14;
            while (m & 0x0400) == 0 {
                m <<= 1;
                e -= 1;
            }
            (sign << 31) | ((e as u32) << 23) | ((m & 0x03ff) << 13)
        }
    } else if exp == 31 {
        (sign << 31) | 0x7f80_0000 | (mant << 13)
    } else {
        (sign << 31) | ((exp + 127 - 15) << 23) | (mant << 13)
    };
    f32::from_bits(f_bits)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn semantic_matches_electricity_bill_by_meaning() {
        let dir = tempdir().unwrap();
        let store = SemanticIndex::open(dir.path().join("semantic.bin"), true, "");
        store.upsert(
            1,
            "EDF_2026_03.pdf",
            "C:\\Users\\Demo\\Documents",
            "Relevé de consommation annuel — compteur Linky 4210 kWh",
        );
        store.upsert(
            2,
            "recette_gateau.txt",
            "C:\\Users\\Demo\\Cuisine",
            "Ingrédients : farine, sucre, oeufs, chocolat noir",
        );
        let cancel = AtomicBool::new(false);
        let hits = store.search("facture électricité", 10, 0.15, |_| true, &cancel);
        assert!(!hits.is_empty());
        assert_eq!(hits[0].0, 1);
        assert!(hits[0].1 > 0.35, "score too low: {}", hits[0].1);
        assert!(hits.iter().all(|&(id, _)| id != 2));
    }

    #[test]
    fn semantic_store_persists_to_disk() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("semantic.bin");
        {
            let store = SemanticIndex::open(path.clone(), true, "");
            store.upsert(
                42,
                "impots_2025.pdf",
                "/docs",
                "avis d'imposition sur le revenu",
            );
            store.save_if_dirty().unwrap();
        }
        let reloaded = SemanticIndex::open(path, true, "");
        assert_eq!(reloaded.status().vectors, 1);
        let cancel = AtomicBool::new(false);
        let hits = reloaded.search("déclaration fiscale", 5, 0.15, |_| true, &cancel);
        assert_eq!(hits.first().map(|h| h.0), Some(42));
    }

    #[test]
    fn missing_external_model_falls_back_gracefully_with_error_message() {
        let dir = tempdir().unwrap();
        let store = SemanticIndex::open(
            dir.path().join("semantic.bin"),
            true,
            dir.path().join("missing.onnx").to_str().unwrap(),
        );
        let status = store.status();
        assert_eq!(status.backend, SemanticBackendKind::Builtin);
        assert!(status.model_error.is_some());
    }

    #[test]
    fn semantic_matches_arabic_and_cross_lingual_documents() {
        let dir = tempdir().unwrap();
        let store = SemanticIndex::open(dir.path().join("semantic.bin"), true, "");
        store.upsert(
            10,
            "كشف_الكهرباء_٢٠٢٦.pdf",
            "C:\\Users\\Demo\\Documents",
            "بيان العداد واستهلاك الطاقة الشهرية",
        );
        store.upsert(
            11,
            "وصفة_الحلوى.txt",
            "C:\\Users\\Demo\\Cuisine",
            "المكونات: دقيق، سكر، بيض، شوكولاتة",
        );
        let cancel = AtomicBool::new(false);
        let ar_hits = store.search("فاتورة كهرباء", 10, 0.20, |_| true, &cancel);
        assert_eq!(ar_hits.first().map(|h| h.0), Some(10));

        let cross_hits = store.search("facture électricité", 10, 0.20, |_| true, &cancel);
        assert_eq!(cross_hits.first().map(|h| h.0), Some(10));
    }
}
