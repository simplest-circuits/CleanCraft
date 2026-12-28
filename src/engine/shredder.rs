//! Data shredder (section 8).
//!
//! Implements the methods M-1..M-4 with M-10..M-14 (default, the 35-pass
//! table and its shuffle, random data from the system generator, no
//! government-named method), the per-file procedure M-20..M-26 and the
//! refusals and warnings M-30 and M-31. The texts of 8.4 (M-40..M-44) are in
//! [`LIMITS`].
//!
//! Nothing can be undone here (U-04). The system questions (random bytes,
//! drive type, volume flags, seek penalty) come in through
//! [`ShredSystem`]; the protected folders through [`ShredEnv`]. The real
//! ones are passed only by [`crate::engine::system`].

use std::path::{Path, PathBuf};

use serde::Serialize;
use sha2::{Digest, Sha256};

use super::common::{
    Control, Progress, Stage, is_drive_path, is_drive_root, is_inside, normalize_path_text,
};
use super::win;
use super::win::fs::{
    ATTR_COMPRESSED, ATTR_DIRECTORY, ATTR_OFFLINE, ATTR_RECALL_ON_DATA_ACCESS, ATTR_RECALL_ON_OPEN,
    ATTR_REPARSE_POINT, ATTR_SPARSE, DRIVE_FIXED, DRIVE_REMOVABLE, VOL_BLOCK_REFCOUNTING,
    VOL_INTEGRITY_STREAMS, VOL_READ_ONLY,
};
use super::win::shredio::ShredHandle;

/// Size of one write buffer (M-23, OC-72).
pub const BUFFER_SIZE: usize = 1024 * 1024;

/// The honest limits of 8.4, for the information box and Help.
pub const LIMITS: [&str; 5] = [
    "On flash storage (SSDs, USB sticks, memory cards) overwriting a file does not reliably remove the old data: the drive keeps spare cells and moves data around by itself, so earlier copies can stay out of reach of any program. Several passes do not help there and only wear the drive.",
    "On any drive, earlier copies can remain where the shredder cannot reach: in shadow copies and restore points, in blocks the drive has remapped, in backups, cloud copies and temporary copies made by programs.",
    "The file's name and the fact that it existed can remain in the file system's change journal and in freed file-table entries. Very small files can be stored inside the file table itself; it is not documented whether an overwrite always reaches them.",
    "The shredder is meant to make ordinary undelete tools fail on a hard disk. For sensitive data on SSDs the reliable measures are full-drive encryption from the start or the drive's built-in sanitize command; CleanCraft offers neither.",
    "Wiping free space is not offered. Windows has its own command for that (cipher /w).",
];

/// The three sentences that summarise 8.4 in the information box of the
/// shredder page (section 8, "What the user sees"). The five texts of
/// [`LIMITS`] are shown in full in Help.
pub const LIMITS_SUMMARY: [&str; 3] = [
    "On SSDs, USB sticks and memory cards overwriting a file does not reliably remove the old data, and several passes do not help there.",
    "On any drive, earlier copies and the file's name can remain where the shredder cannot reach, for example in shadow copies, in backups and in the file system's journal.",
    "The shredder is meant to make ordinary undelete tools fail on a hard disk; for sensitive data on an SSD the reliable measure is full-drive encryption from the start.",
];

/// The sentence of the confirmation dialog.
pub const CONFIRM_TEXT: &str = "This cannot be undone. There is no backup.";

const NOT_LOCAL: u32 = ATTR_OFFLINE | ATTR_RECALL_ON_DATA_ACCESS | ATTR_RECALL_ON_OPEN;
const MAIN_STREAM: &str = "::$DATA";

/// The methods of 8.1. No method carries the name of a government
/// department or a standard number (M-14).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
pub enum Method {
    /// M-1: one pass of zeros (the default, M-10).
    OnePassZeros,
    /// M-2: one pass of random data.
    OnePassRandom,
    /// M-3: three passes of random data.
    ThreePassesRandom,
    /// M-4: the 35 passes of Gutmann's 1996 table.
    Gutmann35,
}

impl Method {
    /// All methods in the order of the drop-down.
    pub const ALL: [Method; 4] = [
        Method::OnePassZeros,
        Method::OnePassRandom,
        Method::ThreePassesRandom,
        Method::Gutmann35,
    ];

    /// The id stored in the settings: `M-1`..`M-4`.
    pub fn id(self) -> &'static str {
        match self {
            Method::OnePassZeros => "M-1",
            Method::OnePassRandom => "M-2",
            Method::ThreePassesRandom => "M-3",
            Method::Gutmann35 => "M-4",
        }
    }

    /// The method for a settings id; anything unknown gives the default.
    pub fn from_id(id: &str) -> Method {
        Method::ALL
            .into_iter()
            .find(|m| m.id() == id)
            .unwrap_or(Method::OnePassZeros)
    }

    /// The name in the drop-down.
    pub fn ui_name(self) -> &'static str {
        match self {
            Method::OnePassZeros => "One pass, zeros (default)",
            Method::OnePassRandom => "One pass, random data",
            Method::ThreePassesRandom => "Three passes, random data",
            Method::Gutmann35 => "35 passes, Gutmann 1996 pattern table",
        }
    }

    /// The line shown under the method, if any (M-12).
    pub fn note(self) -> Option<&'static str> {
        match self {
            Method::Gutmann35 => {
                Some("The author of this method wrote that modern drives never need all 35 passes.")
            }
            _ => None,
        }
    }

    /// True for the methods marked "not useful on this drive" when a flash
    /// warning applies (M-31). They stay selectable.
    pub fn not_useful_on_flash(self) -> bool {
        matches!(self, Method::ThreePassesRandom | Method::Gutmann35)
    }
}

/// One overwrite pass.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum Pass {
    /// Random data from the system generator (M-13).
    Random,
    /// A repeating byte pattern of one or three bytes, starting at the first
    /// byte of the file.
    Pattern(&'static [u8]),
}

/// Passes 5 to 31 of the M-4 table, in the published order (M-11).
pub const GUTMANN_PATTERNS: [&[u8]; 27] = [
    &[0x55],
    &[0xAA],
    &[0x92, 0x49, 0x24],
    &[0x49, 0x24, 0x92],
    &[0x24, 0x92, 0x49],
    &[0x00],
    &[0x11],
    &[0x22],
    &[0x33],
    &[0x44],
    &[0x55],
    &[0x66],
    &[0x77],
    &[0x88],
    &[0x99],
    &[0xAA],
    &[0xBB],
    &[0xCC],
    &[0xDD],
    &[0xEE],
    &[0xFF],
    &[0x92, 0x49, 0x24],
    &[0x49, 0x24, 0x92],
    &[0x24, 0x92, 0x49],
    &[0x6D, 0xB6, 0xDB],
    &[0xB6, 0xDB, 0x6D],
    &[0xDB, 0x6D, 0xB6],
];

/// The system questions the shredder asks. The real implementation is
/// [`crate::engine::system::WindowsShredSystem`].
pub trait ShredSystem {
    /// `BCryptGenRandom` with the system-preferred generator (M-13).
    fn fill_random(&self, buffer: &mut [u8]) -> Result<(), u32>;
    /// `GetDriveTypeW` for a root such as `C:\`.
    fn drive_type(&self, root: &str) -> u32;
    /// The file-system flags of `GetVolumeInformationW` for a root.
    fn volume_flags(&self, root: &str) -> Result<u32, u32>;
    /// `IncursSeekPenalty` of the drive behind a drive letter.
    fn incurs_seek_penalty(&self, drive_letter: char) -> Result<bool, u32>;
}

/// What the shredder needs to know about the PC.
pub struct ShredEnv<'a> {
    /// The system questions.
    pub system: &'a dyn ShredSystem,
    /// Folders in which nothing is shredded: `FOLDERID_Windows`,
    /// `FOLDERID_ProgramFiles`, `FOLDERID_ProgramFilesX86`, CleanCraft's data
    /// folder and program folder (M-30).
    pub protected_trees: Vec<PathBuf>,
    /// Known-folder roots: their contents can be shredded, the folder as a
    /// whole cannot (M-30).
    pub protected_roots: Vec<PathBuf>,
    /// Demo mode only: when set, everything outside this folder is refused
    /// as a protected location. `None` in production.
    pub only_inside: Option<PathBuf>,
}

/// A uniform number in `0..=max` from the system generator, by rejection.
fn random_up_to(system: &dyn ShredSystem, max: u32) -> Result<u32, u32> {
    let range = u64::from(max) + 1;
    let limit = (u64::from(u32::MAX) + 1) / range * range;
    loop {
        let mut bytes = [0u8; 4];
        system.fill_random(&mut bytes)?;
        let value = u64::from(u32::from_le_bytes(bytes));
        if value < limit {
            return Ok((value % range) as u32);
        }
    }
}

/// The passes of a method for one file. For M-4 the 27 pattern passes are
/// shuffled afresh (Fisher–Yates with numbers from the system generator,
/// M-11).
pub fn pass_sequence(method: Method, system: &dyn ShredSystem) -> Result<Vec<Pass>, u32> {
    Ok(match method {
        Method::OnePassZeros => vec![Pass::Pattern(&[0x00])],
        Method::OnePassRandom => vec![Pass::Random],
        Method::ThreePassesRandom => vec![Pass::Random; 3],
        Method::Gutmann35 => {
            let mut patterns: Vec<Pass> =
                GUTMANN_PATTERNS.iter().map(|p| Pass::Pattern(p)).collect();
            for i in (1..patterns.len()).rev() {
                let j = random_up_to(system, i as u32)? as usize;
                patterns.swap(i, j);
            }
            let mut passes = vec![Pass::Random; 4];
            passes.extend(patterns);
            passes.extend([Pass::Random; 4]);
            passes
        }
    })
}

/// Why a file or folder is not shredded (M-20, M-30). The file is
/// untouched.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum Refusal {
    /// Another program has the file open (M-20).
    InUse,
    /// A reparse point or symbolic link.
    Link,
    /// More than one hard link.
    HardLinks,
    /// Not on a fixed or removable drive, or not a drive-letter path.
    DriveType,
    /// A protected location, a drive root or a known-folder root.
    Protected,
    /// A cloud placeholder (G-13).
    CloudPlaceholder,
    /// The volume is read-only.
    ReadOnlyVolume,
    /// The file has a warning (M-31) that the user did not confirm.
    WarningNotConfirmed,
}

impl Refusal {
    /// The reason, shown as `refused: <reason>`.
    pub fn reason(self) -> &'static str {
        match self {
            Refusal::InUse => "in use",
            Refusal::Link => "link",
            Refusal::HardLinks => "the file has more than one name (hard links)",
            Refusal::DriveType => "not on a local drive",
            Refusal::Protected => "protected location",
            Refusal::CloudPlaceholder => "cloud placeholder (the data is not on this disk)",
            Refusal::ReadOnlyVolume => "the drive is read-only",
            Refusal::WarningNotConfirmed => "the warning for this file was not confirmed",
        }
    }
}

/// The warnings of M-31. Shredding is allowed after the user confirmed
/// them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
pub enum Warning {
    /// The file is compressed or sparse.
    SpecialStorage,
    /// The volume may write new data to a new place.
    CopyOnWrite,
    /// The drive looks like flash storage.
    Flash,
}

impl Warning {
    /// The warning text.
    pub fn text(self) -> &'static str {
        match self {
            Warning::SpecialStorage => {
                "Windows stores this file in a special way; overwriting may not reach the old data."
            }
            Warning::CopyOnWrite => {
                "This drive's file system may write new data to a new place instead of over the old data."
            }
            Warning::Flash => {
                "This looks like flash storage (SSD or USB stick). Overwriting a file there does not reliably remove the old data. One pass is enough; more passes only wear the drive."
            }
        }
    }
}

/// M-31: the warnings that follow from a file's attributes and its drive.
pub fn warnings_for(
    attributes: u32,
    volume_flags: u32,
    drive_type: u32,
    seek_penalty: Option<bool>,
) -> Vec<Warning> {
    let mut warnings = Vec::new();
    if attributes & (ATTR_COMPRESSED | ATTR_SPARSE) != 0 {
        warnings.push(Warning::SpecialStorage);
    }
    if volume_flags & (VOL_BLOCK_REFCOUNTING | VOL_INTEGRITY_STREAMS) != 0 {
        warnings.push(Warning::CopyOnWrite);
    }
    if seek_penalty == Some(false) || drive_type == DRIVE_REMOVABLE {
        warnings.push(Warning::Flash);
    }
    warnings
}

/// M-31: for compressed and sparse files M-1 is replaced by M-2, because a
/// sparse file gets no disk space for regions of zeros.
pub fn effective_method(method: Method, attributes: u32) -> Method {
    if method == Method::OnePassZeros && attributes & (ATTR_COMPRESSED | ATTR_SPARSE) != 0 {
        Method::OnePassRandom
    } else {
        method
    }
}

/// What is known about the drive of a path.
#[derive(Debug, Clone, Copy)]
struct Drive {
    drive_type: u32,
    volume_flags: u32,
    seek_penalty: Option<bool>,
}

/// M-30 on the path alone: location and drive. `Ok` carries the drive facts
/// for the warnings.
fn check_location(env: &ShredEnv<'_>, path: &Path, is_folder: bool) -> Result<Drive, Refusal> {
    let text = normalize_path_text(&path.to_string_lossy());
    if !is_drive_path(&text) && !is_drive_root(&text) {
        return Err(Refusal::DriveType);
    }
    if is_drive_root(&text) {
        return Err(Refusal::Protected);
    }
    if let Some(allowed) = &env.only_inside {
        let allowed = normalize_path_text(&allowed.to_string_lossy());
        if !is_inside(&text, &allowed) {
            return Err(Refusal::Protected);
        }
    }
    for tree in &env.protected_trees {
        let tree = normalize_path_text(&tree.to_string_lossy());
        if text == tree || is_inside(&text, &tree) || (is_folder && is_inside(&tree, &text)) {
            return Err(Refusal::Protected);
        }
    }
    for root in &env.protected_roots {
        let root = normalize_path_text(&root.to_string_lossy());
        if text == root || (is_folder && is_inside(&root, &text)) {
            return Err(Refusal::Protected);
        }
    }
    let letter = text.chars().next().ok_or(Refusal::DriveType)?;
    let root = format!("{}:\\", letter.to_ascii_uppercase());
    let drive_type = env.system.drive_type(&root);
    if drive_type != DRIVE_FIXED && drive_type != DRIVE_REMOVABLE {
        return Err(Refusal::DriveType);
    }
    // A drive that does not answer is treated like one that cannot be used.
    let volume_flags = env
        .system
        .volume_flags(&root)
        .map_err(|_| Refusal::DriveType)?;
    if volume_flags & VOL_READ_ONLY != 0 {
        return Err(Refusal::ReadOnlyVolume);
    }
    Ok(Drive {
        drive_type,
        volume_flags,
        seek_penalty: env.system.incurs_seek_penalty(letter).ok(),
    })
}

/// M-30 on the attributes and link count of a file.
fn check_file(attributes: u32, links: u32) -> Result<(), Refusal> {
    if attributes & ATTR_REPARSE_POINT != 0 {
        return Err(Refusal::Link);
    }
    if attributes & NOT_LOCAL != 0 {
        return Err(Refusal::CloudPlaceholder);
    }
    if links > 1 {
        return Err(Refusal::HardLinks);
    }
    Ok(())
}

/// One item of the shredder list, as shown before shredding.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ShredItem {
    /// The path as added.
    pub path: PathBuf,
    /// True for a folder.
    pub is_folder: bool,
    /// Size in bytes: the file, or all files in the folder.
    pub size: u64,
    /// Number of files.
    pub files: u64,
    /// Set when the item as a whole is refused; the reason is shown.
    pub refusal: Option<Refusal>,
    /// Warnings that apply to the item or to files in it (M-31).
    pub warnings: Vec<Warning>,
}

fn add_warnings(into: &mut Vec<Warning>, more: Vec<Warning>) {
    for warning in more {
        if !into.contains(&warning) {
            into.push(warning);
        }
    }
    into.sort();
}

/// Looks at the paths the user added (reads only): size, refusals and
/// warnings for the list and the confirmation dialog.
pub fn inspect(env: &ShredEnv<'_>, paths: &[PathBuf]) -> Vec<ShredItem> {
    paths
        .iter()
        .map(|path| {
            let mut item = ShredItem {
                path: path.clone(),
                is_folder: false,
                size: 0,
                files: 0,
                refusal: None,
                warnings: Vec::new(),
            };
            let Ok(full) = win::fs::full_path(path) else {
                item.refusal = Some(Refusal::DriveType);
                return item;
            };
            let Ok(info) = win::fs::file_info(&full) else {
                // Shown as an item that cannot be shredded; the run reports
                // the error.
                return item;
            };
            item.is_folder = info.attributes & ATTR_DIRECTORY != 0;
            if let Err(refusal) = check_file(info.attributes, 1) {
                item.refusal = Some(refusal);
                return item;
            }
            let drive = match check_location(env, &full, item.is_folder) {
                Ok(drive) => drive,
                Err(refusal) => {
                    item.refusal = Some(refusal);
                    return item;
                }
            };
            if item.is_folder {
                let mut stack = vec![full];
                while let Some(dir) = stack.pop() {
                    for entry in win::fs::read_dir(&dir).unwrap_or_default() {
                        if entry.is_reparse() || entry.attributes & NOT_LOCAL != 0 {
                            continue;
                        }
                        if entry.is_dir() {
                            stack.push(dir.join(&entry.name));
                        } else {
                            item.size = item.size.saturating_add(entry.size);
                            item.files += 1;
                            add_warnings(
                                &mut item.warnings,
                                warnings_for(
                                    entry.attributes,
                                    drive.volume_flags,
                                    drive.drive_type,
                                    drive.seek_penalty,
                                ),
                            );
                        }
                    }
                }
            } else {
                item.size = info.size;
                item.files = 1;
                item.warnings = warnings_for(
                    info.attributes,
                    drive.volume_flags,
                    drive.drive_type,
                    drive.seek_penalty,
                );
            }
            item
        })
        .collect()
}

/// The result of one file (or of a folder that could not be removed).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub enum ShredOutcome {
    /// `shredded`
    Shredded,
    /// `refused: <reason>`; the file is untouched.
    Refused(Refusal),
    /// `failed: <error>`
    Failed(String),
}

impl std::fmt::Display for ShredOutcome {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ShredOutcome::Shredded => f.write_str("shredded"),
            ShredOutcome::Refused(refusal) => write!(f, "refused: {}", refusal.reason()),
            ShredOutcome::Failed(error) => write!(f, "failed: {error}"),
        }
    }
}

/// One line of the result list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ShredResult {
    /// The file or folder.
    pub path: String,
    /// What happened.
    pub outcome: ShredOutcome,
    /// Bytes overwritten and removed (0 unless shredded).
    pub bytes: u64,
    /// The method used when it differs from the one chosen (M-31).
    pub method_used: Option<Method>,
}

/// The result of a shredder run.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct ShredReport {
    /// One line per file, in the order processed.
    pub results: Vec<ShredResult>,
    /// Files shredded.
    pub shredded: u64,
    /// Bytes of the shredded files; they count as freed (ST-04).
    pub bytes: u64,
    /// Files refused or failed.
    pub not_shredded: u64,
    /// True if the run was cancelled before all items were processed.
    pub cancelled: bool,
}

impl ShredReport {
    fn push(
        &mut self,
        path: &Path,
        outcome: ShredOutcome,
        bytes: u64,
        method_used: Option<Method>,
    ) {
        if outcome == ShredOutcome::Shredded {
            self.shredded += 1;
            self.bytes = self.bytes.saturating_add(bytes);
        } else {
            self.not_shredded += 1;
        }
        self.results.push(ShredResult {
            path: path.to_string_lossy().into_owned(),
            outcome,
            bytes,
            method_used,
        });
    }
}

/// The stream operations the overwrite needs; [`ShredHandle`] in
/// production.
trait StreamIo {
    fn size(&self) -> Result<u64, u32>;
    fn seek_start(&self) -> Result<(), u32>;
    fn write_all(&self, data: &[u8]) -> Result<(), u32>;
    fn read(&self, buffer: &mut [u8]) -> Result<usize, u32>;
    fn flush(&self) -> Result<(), u32>;
}

impl StreamIo for ShredHandle {
    fn size(&self) -> Result<u64, u32> {
        ShredHandle::size(self)
    }
    fn seek_start(&self) -> Result<(), u32> {
        ShredHandle::seek_start(self)
    }
    fn write_all(&self, data: &[u8]) -> Result<(), u32> {
        ShredHandle::write_all(self, data)
    }
    fn read(&self, buffer: &mut [u8]) -> Result<usize, u32> {
        ShredHandle::read(self, buffer)
    }
    fn flush(&self) -> Result<(), u32> {
        ShredHandle::flush(self)
    }
}

/// Fills `buffer` with the repeating pattern as it appears at file offset
/// `offset`, so that the pattern repeats from the first byte of the file.
fn fill_pattern(buffer: &mut [u8], pattern: &[u8], offset: u64) {
    if pattern.is_empty() {
        return;
    }
    let start = (offset % pattern.len() as u64) as usize;
    for (slot, byte) in buffer.iter_mut().zip(pattern.iter().cycle().skip(start)) {
        *slot = *byte;
    }
}

enum OverwriteError {
    Windows(u32),
    Verification,
}

impl From<u32> for OverwriteError {
    fn from(code: u32) -> Self {
        OverwriteError::Windows(code)
    }
}

/// M-23 and M-24 for one stream: every pass over the full current length in
/// 1 MiB buffers with a flush after each pass, then verification of the
/// last pass. Returns the stream length.
fn overwrite_stream(
    stream: &dyn StreamIo,
    passes: &[Pass],
    system: &dyn ShredSystem,
    file: &str,
    control: &mut Control<'_>,
) -> Result<u64, OverwriteError> {
    let length = stream.size()?;
    let mut buffer = vec![0u8; BUFFER_SIZE];
    let mut last_hash = None;
    for (index, pass) in passes.iter().enumerate() {
        stream.seek_start()?;
        let mut hasher = Sha256::new();
        let mut done = 0u64;
        while done < length {
            let chunk =
                usize::try_from(length - done).map_or(BUFFER_SIZE, |left| left.min(BUFFER_SIZE));
            let Some(block) = buffer.get_mut(..chunk) else {
                return Err(OverwriteError::Windows(win::ERROR_INVALID_PARAMETER));
            };
            match pass {
                // Every buffer is filled afresh; no random block repeats.
                Pass::Random => system.fill_random(block)?,
                Pass::Pattern(pattern) => fill_pattern(block, pattern, done),
            }
            stream.write_all(block)?;
            hasher.update(&*block);
            done += chunk as u64;
            control.report(&Progress {
                stage: Stage::Shredding,
                category: String::from("shredder"),
                items_done: 0,
                items_total: None,
                current_file: Some(file.to_owned()),
                pass: Some(index as u32 + 1),
                passes: Some(passes.len() as u32),
                bytes_done: done,
                bytes_total: length,
            });
        }
        stream.flush()?;
        last_hash = Some(hasher.finalize());
    }
    // M-24: read the stream back and compare with what the last pass wrote.
    if let Some(expected) = last_hash {
        stream.seek_start()?;
        let mut hasher = Sha256::new();
        let mut done = 0u64;
        while done < length {
            let chunk =
                usize::try_from(length - done).map_or(BUFFER_SIZE, |left| left.min(BUFFER_SIZE));
            let Some(block) = buffer.get_mut(..chunk) else {
                return Err(OverwriteError::Windows(win::ERROR_INVALID_PARAMETER));
            };
            let read = stream.read(block)?;
            if read == 0 {
                return Err(OverwriteError::Verification);
            }
            if let Some(Pass::Pattern(pattern)) = passes.last() {
                // Deterministic data is compared byte for byte.
                let mut wanted = vec![0u8; read];
                fill_pattern(&mut wanted, pattern, done);
                if block.get(..read) != Some(wanted.as_slice()) {
                    return Err(OverwriteError::Verification);
                }
            }
            hasher.update(block.get(..read).unwrap_or_default());
            done += read as u64;
        }
        if hasher.finalize() != expected {
            return Err(OverwriteError::Verification);
        }
    }
    Ok(length)
}

/// A random file name of `length` characters (M-25).
fn random_name(system: &dyn ShredSystem, length: usize) -> Result<String, u32> {
    const ALPHABET: &[u8; 36] = b"abcdefghijklmnopqrstuvwxyz0123456789";
    let mut name = String::with_capacity(length);
    for _ in 0..length.max(1) {
        let index = random_up_to(system, ALPHABET.len() as u32 - 1)? as usize;
        name.push(char::from(ALPHABET.get(index).copied().unwrap_or(b'x')));
    }
    Ok(name)
}

struct FileDone {
    outcome: ShredOutcome,
    bytes: u64,
    method_used: Option<Method>,
}

fn failed(code: u32) -> ShredOutcome {
    ShredOutcome::Failed(match code {
        win::ERROR_ACCESS_DENIED => String::from("access denied"),
        other => format!("Windows error {other}"),
    })
}

/// The procedure of 8.2 for one file.
fn shred_file(
    env: &ShredEnv<'_>,
    path: &Path,
    method: Method,
    warnings_confirmed: bool,
    control: &mut Control<'_>,
) -> FileDone {
    let stop = |outcome: ShredOutcome| FileDone {
        outcome,
        bytes: 0,
        method_used: None,
    };
    let drive = match check_location(env, path, false) {
        Ok(drive) => drive,
        Err(refusal) => return stop(ShredOutcome::Refused(refusal)),
    };
    // A link is refused before anything is opened for writing.
    match win::fs::file_info(path) {
        Ok(info) => {
            if let Err(refusal) = check_file(info.attributes, 1) {
                return stop(ShredOutcome::Refused(refusal));
            }
        }
        Err(code) => return stop(failed(code)),
    }
    // M-20
    let handle = match ShredHandle::open(path) {
        Ok(handle) => handle,
        Err(win::ERROR_SHARING_VIOLATION) => return stop(ShredOutcome::Refused(Refusal::InUse)),
        Err(code) => return stop(failed(code)),
    };
    // M-21
    let info = match handle.info() {
        Ok(info) => info,
        Err(code) => return stop(failed(code)),
    };
    if info.attributes & ATTR_DIRECTORY != 0 {
        return stop(ShredOutcome::Failed(String::from("not a file")));
    }
    if let Err(refusal) = check_file(info.attributes, info.links) {
        return stop(ShredOutcome::Refused(refusal));
    }
    let warnings = warnings_for(
        info.attributes,
        drive.volume_flags,
        drive.drive_type,
        drive.seek_penalty,
    );
    if !warnings.is_empty() && !warnings_confirmed {
        return stop(ShredOutcome::Refused(Refusal::WarningNotConfirmed));
    }
    let used = effective_method(method, info.attributes);
    let method_used = (used != method).then_some(used);
    let stop = |outcome: ShredOutcome| FileDone {
        outcome,
        bytes: 0,
        method_used,
    };
    let passes = match pass_sequence(used, env.system) {
        Ok(passes) => passes,
        Err(code) => return stop(failed(code)),
    };
    let shown = path.to_string_lossy().into_owned();
    let overwrite_error = |error: OverwriteError| match error {
        OverwriteError::Windows(code) => failed(code),
        OverwriteError::Verification => ShredOutcome::Failed(String::from("verification")),
    };
    // M-22: every named stream is overwritten like the main stream.
    let streams = match win::shredio::list_streams(path) {
        Ok(streams) => streams,
        Err(code) => return stop(failed(code)),
    };
    let mut bytes = 0u64;
    for stream in streams.iter().filter(|s| s.name != MAIN_STREAM) {
        let stream_handle = match ShredHandle::open_stream(path, &stream.name) {
            Ok(handle) => handle,
            Err(win::ERROR_SHARING_VIOLATION) => {
                return stop(ShredOutcome::Refused(Refusal::InUse));
            }
            Err(code) => return stop(failed(code)),
        };
        match overwrite_stream(&stream_handle, &passes, env.system, &shown, control) {
            Ok(length) => bytes = bytes.saturating_add(length),
            Err(error) => return stop(overwrite_error(error)),
        }
    }
    // M-23, M-24 on the main stream. On a verification mismatch the file is
    // left in place, overwritten but not deleted.
    match overwrite_stream(&handle, &passes, env.system, &shown, control) {
        Ok(length) => bytes = bytes.saturating_add(length),
        Err(error) => return stop(overwrite_error(error)),
    }
    // M-25: rename to a random name of the same length in the same folder,
    // set the length to zero, mark for deletion, close.
    if let (Some(parent), Some(name)) = (path.parent(), path.file_name()) {
        let length = name.to_string_lossy().chars().count();
        for _ in 0..4 {
            let Ok(new_name) = random_name(env.system, length) else {
                break;
            };
            // A failed rename (for example a name that is taken) does not
            // stop the deletion of the overwritten file.
            if handle.rename(&parent.join(new_name)).is_ok() {
                break;
            }
        }
    }
    if let Err(code) = handle.truncate() {
        return stop(failed(code));
    }
    if let Err(code) = handle.mark_for_deletion() {
        return stop(failed(code));
    }
    drop(handle);
    FileDone {
        outcome: ShredOutcome::Shredded,
        bytes,
        method_used,
    }
}

/// M-26: files depth-first, then the folders that are now empty.
fn shred_folder(
    env: &ShredEnv<'_>,
    folder: &Path,
    method: Method,
    warnings_confirmed: bool,
    report: &mut ShredReport,
    control: &mut Control<'_>,
) {
    // (path, entered) pairs give a post-order walk without recursion.
    let mut stack: Vec<(PathBuf, bool)> = vec![(folder.to_path_buf(), false)];
    let mut complete = true;
    while let Some((dir, entered)) = stack.pop() {
        if entered {
            // Fails for a folder that still holds something; it then stays.
            if win::fs::remove_dir(&dir).is_err() {
                complete = false;
            }
            continue;
        }
        if control.cancelled() {
            report.cancelled = true;
            return;
        }
        let entries = match win::fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(code) => {
                report.push(&dir, failed(code), 0, None);
                complete = false;
                continue;
            }
        };
        stack.push((dir.clone(), true));
        for entry in entries {
            let path = dir.join(&entry.name);
            // Reparse points inside are neither followed nor shredded.
            if entry.is_reparse() {
                report.push(&path, ShredOutcome::Refused(Refusal::Link), 0, None);
            } else if entry.attributes & NOT_LOCAL != 0 {
                report.push(
                    &path,
                    ShredOutcome::Refused(Refusal::CloudPlaceholder),
                    0,
                    None,
                );
            } else if entry.is_dir() {
                stack.push((path, false));
            } else if control.cancelled() {
                report.cancelled = true;
                return;
            } else {
                let done = shred_file(env, &path, method, warnings_confirmed, control);
                report.push(&path, done.outcome, done.bytes, done.method_used);
            }
        }
    }
    if !complete {
        report.push(
            folder,
            ShredOutcome::Failed(String::from(
                "the folder still holds items that were not shredded",
            )),
            0,
            None,
        );
    }
}

/// Shreds the given files and folders (after the user ticked "I understand"
/// in the confirmation dialog). There is no undo.
///
/// `warnings_confirmed` states that the dialog showed every warning of
/// [`inspect`]; without it, files that carry a warning are refused. Cancel
/// stops before the next file; a file is never left half overwritten by a
/// cancel.
pub fn shred(
    env: &ShredEnv<'_>,
    paths: &[PathBuf],
    method: Method,
    warnings_confirmed: bool,
    control: &mut Control<'_>,
) -> ShredReport {
    let mut report = ShredReport::default();
    for path in paths {
        if report.cancelled || control.cancelled() {
            report.cancelled = true;
            break;
        }
        let full = match win::fs::full_path(path) {
            Ok(full) => full,
            Err(code) => {
                report.push(path, failed(code), 0, None);
                continue;
            }
        };
        let info = match win::fs::file_info(&full) {
            Ok(info) => info,
            Err(code) => {
                report.push(&full, failed(code), 0, None);
                continue;
            }
        };
        if let Err(refusal) = check_file(info.attributes, 1) {
            report.push(&full, ShredOutcome::Refused(refusal), 0, None);
        } else if info.attributes & ATTR_DIRECTORY != 0 {
            match check_location(env, &full, true) {
                Ok(_) => shred_folder(env, &full, method, warnings_confirmed, &mut report, control),
                Err(refusal) => report.push(&full, ShredOutcome::Refused(refusal), 0, None),
            }
        } else {
            let done = shred_file(env, &full, method, warnings_confirmed, control);
            report.push(&full, done.outcome, done.bytes, done.method_used);
        }
    }
    report
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::testutil::{TempDir, make_junction, with_control, write_file};
    use std::cell::{Cell, RefCell};
    use std::os::windows::fs::OpenOptionsExt;
    use std::sync::atomic::AtomicBool;

    /// A scripted system: counting "random" bytes and a drive that answers
    /// as the test says.
    struct FakeSystem {
        counter: Cell<u8>,
        random_calls: Cell<u32>,
        drive_type: Cell<u32>,
        volume_flags: Cell<u32>,
        seek_penalty: Cell<Option<bool>>,
        /// When set, real random bytes are used instead of the counter.
        real_random: bool,
    }

    impl FakeSystem {
        fn new() -> FakeSystem {
            FakeSystem {
                counter: Cell::new(0),
                random_calls: Cell::new(0),
                drive_type: Cell::new(DRIVE_FIXED),
                volume_flags: Cell::new(0),
                seek_penalty: Cell::new(Some(true)),
                real_random: false,
            }
        }
    }

    impl ShredSystem for FakeSystem {
        fn fill_random(&self, buffer: &mut [u8]) -> Result<(), u32> {
            self.random_calls.set(self.random_calls.get() + 1);
            if self.real_random {
                return win::random::fill_random(buffer);
            }
            for slot in buffer {
                self.counter.set(self.counter.get().wrapping_add(1));
                *slot = self.counter.get();
            }
            Ok(())
        }
        fn drive_type(&self, _root: &str) -> u32 {
            self.drive_type.get()
        }
        fn volume_flags(&self, _root: &str) -> Result<u32, u32> {
            Ok(self.volume_flags.get())
        }
        fn incurs_seek_penalty(&self, _letter: char) -> Result<bool, u32> {
            self.seek_penalty.get().ok_or(1)
        }
    }

    fn env<'a>(system: &'a FakeSystem, tmp: &TempDir) -> ShredEnv<'a> {
        ShredEnv {
            system,
            protected_trees: vec![tmp.path().join("Windows"), tmp.path().join("data")],
            protected_roots: vec![
                tmp.path().join("Profile"),
                tmp.path().join("Profile").join("Documents"),
            ],
            only_inside: None,
        }
    }

    fn run(env: &ShredEnv<'_>, paths: &[PathBuf], method: Method, confirmed: bool) -> ShredReport {
        with_control(|c| shred(env, paths, method, confirmed, c))
    }

    fn outcome_of(report: &ShredReport, path: &Path) -> ShredOutcome {
        report
            .results
            .iter()
            .find(|r| Path::new(&r.path) == path)
            .unwrap_or_else(|| panic!("no result for {}", path.display()))
            .outcome
            .clone()
    }

    #[test]
    fn m1_to_m4_pass_sequences() {
        let system = FakeSystem::new();
        assert_eq!(
            pass_sequence(Method::OnePassZeros, &system).expect("m1"),
            [Pass::Pattern(&[0x00])]
        );
        assert_eq!(
            pass_sequence(Method::OnePassRandom, &system).expect("m2"),
            [Pass::Random]
        );
        assert_eq!(
            pass_sequence(Method::ThreePassesRandom, &system).expect("m3"),
            [Pass::Random; 3]
        );
        assert_eq!(
            system.random_calls.get(),
            0,
            "only M-4 needs numbers for its order"
        );

        let m4 = pass_sequence(Method::Gutmann35, &system).expect("m4");
        assert_eq!(m4.len(), 35);
        // Passes 1–4 and 32–35 are random, 5–31 are the published patterns
        // in some order.
        assert!(m4[..4].iter().chain(&m4[31..]).all(|p| *p == Pass::Random));
        let sorted = |passes: &[Pass]| {
            let mut patterns: Vec<Vec<u8>> = passes
                .iter()
                .map(|p| match p {
                    Pass::Pattern(bytes) => bytes.to_vec(),
                    Pass::Random => panic!("random pass among the patterns"),
                })
                .collect();
            patterns.sort();
            patterns
        };
        let published: Vec<Pass> = GUTMANN_PATTERNS.iter().map(|p| Pass::Pattern(p)).collect();
        assert_eq!(sorted(&m4[4..31]), sorted(&published));
        // The table itself: 27 patterns of one or three bytes; the three
        // rotations of each three-byte group are all present.
        assert!(
            GUTMANN_PATTERNS
                .iter()
                .all(|p| p.len() == 1 || p.len() == 3)
        );
        for byte in 0..=0xFu8 {
            assert!(
                GUTMANN_PATTERNS.contains(&[byte * 0x11].as_slice()),
                "{byte:x}"
            );
        }
        for group in [[0x92u8, 0x49, 0x24], [0x6D, 0xB6, 0xDB]] {
            for shift in 0..3 {
                let rotated = [group[shift], group[(shift + 1) % 3], group[(shift + 2) % 3]];
                assert!(GUTMANN_PATTERNS.contains(&rotated.as_slice()));
            }
        }
        // The order is drawn afresh per file from the system generator.
        let real = FakeSystem {
            real_random: true,
            ..FakeSystem::new()
        };
        let orders: Vec<Vec<Pass>> = (0..4)
            .map(|_| pass_sequence(Method::Gutmann35, &real).expect("m4"))
            .collect();
        assert!(
            orders.iter().any(|o| o != &orders[0]),
            "four shuffles gave the same order"
        );
        assert!(real.random_calls.get() >= 4 * 26);
        for order in &orders {
            assert_eq!(sorted(&order[4..31]), sorted(&published));
        }
    }

    #[test]
    fn method_ids_names_and_default() {
        assert_eq!(Method::from_id("M-4"), Method::Gutmann35);
        assert_eq!(Method::from_id("DoD"), Method::OnePassZeros);
        for method in Method::ALL {
            assert_eq!(Method::from_id(method.id()), method);
            assert!(crate::engine::settings::SHREDDER_METHOD_CHOICES.contains(&method.id()));
            // M-14
            let name = method.ui_name().to_lowercase();
            assert!(!name.contains("dod") && !name.contains("nsa") && !name.contains("5220"));
        }
        assert!(Method::Gutmann35.note().is_some());
        assert!(Method::OnePassZeros.note().is_none());
        assert!(
            Method::Gutmann35.not_useful_on_flash()
                && Method::ThreePassesRandom.not_useful_on_flash()
        );
        assert!(
            !Method::OnePassZeros.not_useful_on_flash()
                && !Method::OnePassRandom.not_useful_on_flash()
        );
    }

    #[test]
    fn three_byte_patterns_repeat_from_the_first_byte_across_buffers() {
        let pattern = [0x92u8, 0x49, 0x24];
        let mut first = [0u8; 7];
        fill_pattern(&mut first, &pattern, 0);
        assert_eq!(first, [0x92, 0x49, 0x24, 0x92, 0x49, 0x24, 0x92]);
        // The next buffer continues where the first one stopped.
        let mut second = [0u8; 4];
        fill_pattern(&mut second, &pattern, 7);
        assert_eq!(second, [0x49, 0x24, 0x92, 0x49]);
    }

    /// Overwrites a fixture file with the given passes and leaves it in
    /// place, to look at what was written.
    fn overwrite_in_place(
        path: &Path,
        passes: &[Pass],
        system: &FakeSystem,
    ) -> (Vec<u8>, Vec<(u32, u64, u64)>) {
        let handle = ShredHandle::open(path).expect("open");
        let cancel = AtomicBool::new(false);
        let seen = RefCell::new(Vec::new());
        let mut sink = |p: &Progress| {
            seen.borrow_mut()
                .push((p.pass.unwrap_or(0), p.bytes_done, p.bytes_total));
        };
        let mut control = Control::new(&cancel, &mut sink);
        let result = overwrite_stream(&handle, passes, system, "file", &mut control);
        assert!(result.is_ok(), "overwrite failed");
        drop(handle);
        (std::fs::read(path).expect("read"), seen.into_inner())
    }

    #[test]
    fn m23_every_pass_covers_the_whole_length_and_the_length_stays() {
        let tmp = TempDir::new("shred");
        let path = tmp.path().join("big.bin");
        let length = BUFFER_SIZE + 5;
        write_file(&path, &vec![0xEEu8; length]);
        let system = FakeSystem::new();

        // Zeros.
        let (content, progress) = overwrite_in_place(&path, &[Pass::Pattern(&[0x00])], &system);
        assert_eq!(content.len(), length);
        assert!(content.iter().all(|b| *b == 0));
        assert_eq!(progress.last(), Some(&(1, length as u64, length as u64)));

        // A three-byte pattern after a random pass: the last pass is what
        // stays, and it crosses the buffer boundary without a break.
        let passes = [Pass::Random, Pass::Pattern(&[0x92, 0x49, 0x24])];
        let (content, progress) = overwrite_in_place(&path, &passes, &system);
        assert_eq!(content.len(), length);
        assert!(
            content
                .iter()
                .enumerate()
                .all(|(i, b)| *b == [0x92, 0x49, 0x24][i % 3])
        );
        // Each pass reports its number and reaches the full length.
        for pass in 1..=2u32 {
            assert!(
                progress.contains(&(pass, length as u64, length as u64)),
                "pass {pass}"
            );
        }
        assert!(
            progress.windows(2).all(|w| w[0].0 <= w[1].0),
            "passes run in order"
        );

        // Random data: a fresh fill for every buffer, and the content is
        // what the generator delivered.
        let before = system.random_calls.get();
        let (content, _) = overwrite_in_place(&path, &[Pass::Random], &system);
        assert_eq!(system.random_calls.get() - before, 2);
        assert_eq!(content.len(), length);
        assert_ne!(content[..16], content[BUFFER_SIZE - 16..BUFFER_SIZE]);
        assert!(
            content
                .windows(2)
                .take(1000)
                .all(|w| w[1] == w[0].wrapping_add(1))
        );
    }

    /// A stream that returns something else than what was written.
    struct LyingStream {
        data: RefCell<Vec<u8>>,
        position: Cell<usize>,
        corrupt_at: Option<usize>,
        short: bool,
    }

    impl StreamIo for LyingStream {
        fn size(&self) -> Result<u64, u32> {
            Ok(self.data.borrow().len() as u64)
        }
        fn seek_start(&self) -> Result<(), u32> {
            self.position.set(0);
            Ok(())
        }
        fn write_all(&self, data: &[u8]) -> Result<(), u32> {
            let start = self.position.get();
            self.data.borrow_mut()[start..start + data.len()].copy_from_slice(data);
            self.position.set(start + data.len());
            Ok(())
        }
        fn read(&self, buffer: &mut [u8]) -> Result<usize, u32> {
            let start = self.position.get();
            let data = self.data.borrow();
            let mut count = buffer.len().min(data.len() - start);
            if self.short {
                count = count.min(3);
            }
            buffer[..count].copy_from_slice(&data[start..start + count]);
            if let Some(at) = self.corrupt_at
                && at >= start
                && at < start + count
            {
                buffer[at - start] ^= 0x01;
            }
            self.position.set(start + count);
            Ok(count)
        }
        fn flush(&self) -> Result<(), u32> {
            Ok(())
        }
    }

    #[test]
    fn m24_verification_compares_what_was_read_back() {
        let system = FakeSystem::new();
        let attempt = |corrupt_at: Option<usize>, short: bool, passes: &[Pass]| {
            let stream = LyingStream {
                data: RefCell::new(vec![7u8; 100]),
                position: Cell::new(0),
                corrupt_at,
                short,
            };
            with_control(|c| overwrite_stream(&stream, passes, &system, "f", c)).is_ok()
        };
        for passes in [
            vec![Pass::Pattern(&[0x00])],
            vec![Pass::Random],
            vec![Pass::Pattern(&[0x92, 0x49, 0x24])],
        ] {
            assert!(attempt(None, false, &passes));
            // Short reads are not an error as long as the data is right.
            assert!(attempt(None, true, &passes));
            assert!(!attempt(Some(0), false, &passes), "first byte differs");
            assert!(!attempt(Some(99), true, &passes), "last byte differs");
        }
    }

    #[test]
    fn every_method_shreds_a_file_and_removes_it() {
        let tmp = TempDir::new("shred");
        let system = FakeSystem {
            real_random: true,
            ..FakeSystem::new()
        };
        let env = env(&system, &tmp);
        for method in Method::ALL {
            let path = tmp.path().join(format!("secret-{}.txt", method.id()));
            write_file(&path, b"account number 12345");
            let before: Vec<_> = std::fs::read_dir(tmp.path()).expect("list").collect();
            let report = run(&env, std::slice::from_ref(&path), method, false);
            assert_eq!(
                outcome_of(&report, &path),
                ShredOutcome::Shredded,
                "{}",
                method.id()
            );
            assert_eq!(report.results[0].outcome.to_string(), "shredded");
            assert_eq!(
                (report.shredded, report.bytes, report.not_shredded),
                (1, 20, 0)
            );
            assert_eq!(report.results[0].method_used, None);
            assert!(!path.exists());
            // Nothing is left behind under another name.
            let after = std::fs::read_dir(tmp.path()).expect("list").count();
            assert_eq!(after, before.len() - 1);
        }
        // An empty file has nothing to overwrite and is removed as well.
        let empty = tmp.path().join("empty.txt");
        write_file(&empty, b"");
        assert_eq!(
            outcome_of(
                &run(&env, std::slice::from_ref(&empty), Method::Gutmann35, false),
                &empty
            ),
            ShredOutcome::Shredded
        );
        assert!(!empty.exists());
    }

    #[test]
    fn m20_a_file_in_use_is_refused_and_untouched() {
        let tmp = TempDir::new("shred");
        let system = FakeSystem::new();
        let env = env(&system, &tmp);
        let path = tmp.path().join("open.txt");
        write_file(&path, b"still needed");
        let held = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(7)
            .open(&path)
            .expect("open");
        let report = run(
            &env,
            std::slice::from_ref(&path),
            Method::OnePassZeros,
            true,
        );
        assert_eq!(
            outcome_of(&report, &path),
            ShredOutcome::Refused(Refusal::InUse)
        );
        assert_eq!(report.results[0].outcome.to_string(), "refused: in use");
        drop(held);
        assert_eq!(std::fs::read(&path).expect("read"), b"still needed");
        // A path that does not exist is a failure, not a refusal.
        let missing = tmp.path().join("missing.txt");
        assert!(matches!(
            outcome_of(
                &run(
                    &env,
                    std::slice::from_ref(&missing),
                    Method::OnePassZeros,
                    true
                ),
                &missing
            ),
            ShredOutcome::Failed(_)
        ));
    }

    #[test]
    fn m22_named_streams_are_overwritten_and_counted() {
        let tmp = TempDir::new("shred");
        let system = FakeSystem::new();
        let env = env(&system, &tmp);
        let path = tmp.path().join("with-streams.txt");
        write_file(&path, b"main content");
        let mut stream_path = path.clone().into_os_string();
        stream_path.push(":hidden");
        if std::fs::write(&stream_path, b"alternate data").is_err() {
            // The file system of the temporary folder has no named streams.
            return;
        }
        let names: Vec<String> = win::shredio::list_streams(&path)
            .expect("streams")
            .into_iter()
            .map(|s| s.name)
            .collect();
        assert!(names.contains(&String::from(":hidden:$DATA")));
        let report = run(
            &env,
            std::slice::from_ref(&path),
            Method::OnePassRandom,
            false,
        );
        assert_eq!(outcome_of(&report, &path), ShredOutcome::Shredded);
        assert_eq!(report.bytes, 12 + 14);
        assert!(!path.exists());
    }

    #[test]
    fn m30_refusals_leave_the_file_untouched() {
        let tmp = TempDir::new("shred");
        let system = FakeSystem::new();
        let env = env(&system, &tmp);
        let content = b"do not touch";
        let check = |path: &Path, refusal: Refusal| {
            let report = run(&env, &[path.to_path_buf()], Method::OnePassZeros, true);
            assert_eq!(
                outcome_of(&report, path),
                ShredOutcome::Refused(refusal),
                "{}",
                path.display()
            );
            assert_eq!((report.shredded, report.bytes), (0, 0));
        };

        // More than one hard link.
        let original = tmp.path().join("linked.txt");
        write_file(&original, content);
        let second_name = tmp.path().join("second-name.txt");
        std::fs::hard_link(&original, &second_name).expect("hard link");
        check(&original, Refusal::HardLinks);
        assert_eq!(std::fs::read(&second_name).expect("read"), content);

        // Protected trees: anything inside, the folder itself, and a folder
        // that contains one.
        let system_file = tmp
            .path()
            .join("Windows")
            .join("System32")
            .join("driver.sys");
        write_file(&system_file, content);
        check(&system_file, Refusal::Protected);
        check(&tmp.path().join("Windows"), Refusal::Protected);
        check(
            &tmp.path().join("Windows").join("System32"),
            Refusal::Protected,
        );
        check(tmp.path(), Refusal::Protected);
        assert_eq!(std::fs::read(&system_file).expect("read"), content);

        // Known-folder roots: the folder as a whole is refused, its content
        // can be shredded.
        let documents = tmp.path().join("Profile").join("Documents");
        let letter = documents.join("letter.txt");
        write_file(&letter, content);
        write_file(&documents.join("Sub").join("note.txt"), content);
        check(&documents, Refusal::Protected);
        check(&tmp.path().join("Profile"), Refusal::Protected);
        assert!(letter.is_file());
        let report = run(
            &env,
            &[letter.clone(), documents.join("Sub")],
            Method::OnePassZeros,
            true,
        );
        assert_eq!(report.shredded, 2);
        assert!(!letter.exists() && !documents.join("Sub").exists() && documents.is_dir());

        // A drive root and a path that is not on a drive letter.
        check(Path::new(r"C:\"), Refusal::Protected);
        let plain = tmp.path().join("plain.txt");
        write_file(&plain, content);

        // Drive types: network, optical and unknown drives are refused.
        for drive_type in [0u32, 1, 4, 5, 6] {
            system.drive_type.set(drive_type);
            check(&plain, Refusal::DriveType);
        }
        system.drive_type.set(DRIVE_FIXED);
        // A read-only volume.
        system.volume_flags.set(VOL_READ_ONLY);
        check(&plain, Refusal::ReadOnlyVolume);
        system.volume_flags.set(0);
        assert_eq!(std::fs::read(&plain).expect("read"), content);

        // Attribute-based refusals.
        assert_eq!(check_file(ATTR_REPARSE_POINT, 1), Err(Refusal::Link));
        for cloud in [
            ATTR_OFFLINE,
            ATTR_RECALL_ON_DATA_ACCESS,
            ATTR_RECALL_ON_OPEN,
        ] {
            assert_eq!(check_file(cloud, 1), Err(Refusal::CloudPlaceholder));
        }
        assert_eq!(check_file(0x20, 2), Err(Refusal::HardLinks));
        assert_eq!(check_file(0x20, 1), Ok(()));
    }

    #[test]
    fn m26_folders_depth_first_and_links_inside_are_refused() {
        let tmp = TempDir::new("shred");
        let system = FakeSystem::new();
        let env = env(&system, &tmp);
        let folder = tmp.path().join("project");
        write_file(&folder.join("a.txt"), b"aaaa");
        write_file(&folder.join("deep").join("deeper").join("b.txt"), b"bbbbbb");
        std::fs::create_dir_all(folder.join("empty")).expect("dir");
        let outside = tmp.path().join("outside");
        write_file(&outside.join("keep.txt"), b"keep");
        let junction = folder.join("link-to-outside");
        assert!(
            make_junction(&junction, &outside),
            "the junction fixture could not be created"
        );

        let items = inspect(&env, std::slice::from_ref(&folder));
        assert_eq!(
            (items[0].is_folder, items[0].files, items[0].size),
            (true, 2, 10)
        );
        assert_eq!(items[0].refusal, None);

        let report = run(
            &env,
            std::slice::from_ref(&folder),
            Method::OnePassZeros,
            false,
        );
        assert_eq!((report.shredded, report.bytes), (2, 10));
        assert_eq!(
            outcome_of(&report, &junction),
            ShredOutcome::Refused(Refusal::Link)
        );
        assert_eq!(outcome_of(&report, &junction).to_string(), "refused: link");
        // The link's target is untouched, the link itself stays, and so the
        // folder that holds it stays; the empty folders are gone.
        assert_eq!(
            std::fs::read(outside.join("keep.txt")).expect("read"),
            b"keep"
        );
        assert!(junction.exists());
        assert!(folder.is_dir());
        assert!(
            !folder.join("deep").exists()
                && !folder.join("empty").exists()
                && !folder.join("a.txt").exists()
        );
        assert!(matches!(
            outcome_of(&report, &folder),
            ShredOutcome::Failed(_)
        ));

        // A junction given directly is refused as a link.
        let report = run(
            &env,
            std::slice::from_ref(&junction),
            Method::OnePassZeros,
            false,
        );
        assert_eq!(
            outcome_of(&report, &junction),
            ShredOutcome::Refused(Refusal::Link)
        );
        assert!(outside.join("keep.txt").is_file());

        // Without the link the whole folder goes.
        std::fs::remove_dir(&junction).expect("remove junction");
        write_file(&folder.join("c.txt"), b"c");
        let report = run(
            &env,
            std::slice::from_ref(&folder),
            Method::ThreePassesRandom,
            false,
        );
        assert_eq!(report.not_shredded, 0);
        assert!(!folder.exists());
    }

    #[test]
    fn m31_warnings_must_be_confirmed_and_change_the_method() {
        // The pure rules.
        assert!(warnings_for(0x20, 0, DRIVE_FIXED, Some(true)).is_empty());
        assert!(
            warnings_for(0x20, 0, DRIVE_FIXED, None).is_empty(),
            "a drive that does not answer gives no flash warning"
        );
        assert_eq!(
            warnings_for(ATTR_COMPRESSED, 0, DRIVE_FIXED, Some(true)),
            [Warning::SpecialStorage]
        );
        assert_eq!(
            warnings_for(ATTR_SPARSE, 0, DRIVE_FIXED, Some(true)),
            [Warning::SpecialStorage]
        );
        assert_eq!(
            warnings_for(0, VOL_BLOCK_REFCOUNTING, DRIVE_FIXED, Some(true)),
            [Warning::CopyOnWrite]
        );
        assert_eq!(
            warnings_for(0, VOL_INTEGRITY_STREAMS, DRIVE_FIXED, Some(true)),
            [Warning::CopyOnWrite]
        );
        assert_eq!(
            warnings_for(0, 0, DRIVE_FIXED, Some(false)),
            [Warning::Flash]
        );
        assert_eq!(
            warnings_for(0, 0, DRIVE_REMOVABLE, Some(true)),
            [Warning::Flash]
        );
        assert_eq!(
            effective_method(Method::OnePassZeros, ATTR_SPARSE),
            Method::OnePassRandom
        );
        assert_eq!(
            effective_method(Method::OnePassZeros, ATTR_COMPRESSED),
            Method::OnePassRandom
        );
        assert_eq!(
            effective_method(Method::OnePassZeros, 0x20),
            Method::OnePassZeros
        );
        assert_eq!(
            effective_method(Method::Gutmann35, ATTR_SPARSE),
            Method::Gutmann35
        );

        // On a drive that looks like flash storage.
        let tmp = TempDir::new("shred");
        let system = FakeSystem::new();
        system.seek_penalty.set(Some(false));
        let env = env(&system, &tmp);
        let path = tmp.path().join("on-ssd.txt");
        write_file(&path, b"1234");
        let items = inspect(&env, std::slice::from_ref(&path));
        assert_eq!(items[0].warnings, [Warning::Flash]);
        assert_eq!(
            (items[0].size, items[0].files, items[0].is_folder),
            (4, 1, false)
        );
        let report = run(
            &env,
            std::slice::from_ref(&path),
            Method::OnePassZeros,
            false,
        );
        assert_eq!(
            outcome_of(&report, &path),
            ShredOutcome::Refused(Refusal::WarningNotConfirmed)
        );
        assert_eq!(std::fs::read(&path).expect("read"), b"1234");
        let report = run(
            &env,
            std::slice::from_ref(&path),
            Method::OnePassZeros,
            true,
        );
        assert_eq!(outcome_of(&report, &path), ShredOutcome::Shredded);
        assert!(!path.exists());
    }

    #[test]
    fn inspect_shows_refusals_before_anything_happens() {
        let tmp = TempDir::new("shred");
        let system = FakeSystem::new();
        let env = env(&system, &tmp);
        let protected = tmp.path().join("data").join("settings.json");
        write_file(&protected, b"{}");
        let fine = tmp.path().join("fine.txt");
        write_file(&fine, b"12345");
        let items = inspect(
            &env,
            &[protected.clone(), fine.clone(), tmp.path().join("missing")],
        );
        assert_eq!(items[0].refusal, Some(Refusal::Protected));
        assert_eq!((items[1].refusal, items[1].size), (None, 5));
        assert_eq!((items[2].refusal, items[2].files), (None, 0));
        assert!(protected.is_file() && fine.is_file());
    }

    #[test]
    fn cancel_stops_before_the_next_file() {
        let tmp = TempDir::new("shred");
        let system = FakeSystem::new();
        let env = env(&system, &tmp);
        let first = tmp.path().join("first.txt");
        let second = tmp.path().join("second.txt");
        write_file(&first, b"1");
        write_file(&second, b"2");
        let cancel = AtomicBool::new(false);
        // Cancel as soon as the first file reports progress.
        let mut sink = |_: &Progress| cancel.store(true, std::sync::atomic::Ordering::SeqCst);
        let mut control = Control::new(&cancel, &mut sink);
        let report = shred(
            &env,
            &[first.clone(), second.clone()],
            Method::OnePassZeros,
            false,
            &mut control,
        );
        assert!(report.cancelled);
        assert_eq!(report.shredded, 1);
        assert!(!first.exists(), "the file in work is finished");
        assert_eq!(std::fs::read(&second).expect("read"), b"2");
    }
}
