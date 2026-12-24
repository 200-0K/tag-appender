//! Which files are what, and how each is shown. Supporting a new format starts here.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Image,
    Video,
    Audio,
    Document,
    Project,
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Viewer {
    /// What `preview::view` finds in the file.
    Picture,
    /// Video and sound.
    Player,
    Pdf,
    Text,
    /// Nothing to show beyond the system's thumbnail and the file's details.
    Details,
}

/// What a picture is like, as far as it matters for showing and saving it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Nature {
    Plain,
    /// Without sharp edges or empty areas.
    Photo,
    /// Sharp at any size.
    Drawing,
    Animation,
    /// From Photoshop.
    Layers,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Format {
    pub kind: Kind,
    pub viewer: Viewer,
    pub nature: Nature,
}

pub fn of(extension: &[u8]) -> Format {
    use {Kind::*, Nature::*, Viewer::*};
    let ext = extension.to_ascii_lowercase();
    let (kind, viewer, nature) = match ext.as_slice() {
        b"jpg" | b"jpeg" | b"jfif" | b"avif" | b"jp2" | b"j2k" | b"heic" | b"heif" => (Image, Picture, Photo),
        b"dng" | b"nef" | b"nrw" | b"cr2" | b"arw" | b"sr2" | b"pef" | b"rw2" | b"orf" | b"raf" | b"srw" | b"cr3" => {
            (Image, Picture, Photo)
        }
        b"png" | b"apng" | b"webp" | b"bmp" | b"ico" | b"tif" | b"tiff" | b"tga" | b"exr" | b"hdr" | b"qoi" | b"dds" | b"jxl" => {
            (Image, Picture, Plain)
        }
        b"svg" => (Image, Picture, Drawing),
        b"gif" => (Image, Picture, Animation),
        b"mp4" | b"m4v" | b"mkv" | b"webm" | b"mov" | b"avi" | b"wmv" | b"flv" | b"mpg" | b"mpeg" | b"m2ts" | b"mts" | b"ts"
        | b"vob" | b"ogv" | b"3gp" | b"mxf" | b"asf" | b"divx" | b"rmvb" => (Video, Player, Plain),
        b"mp3" | b"wav" | b"ogg" | b"oga" | b"opus" | b"flac" | b"m4a" | b"aac" | b"wma" | b"aif" | b"aiff" | b"alac"
        | b"ape" | b"mka" | b"ac3" | b"dts" => (Audio, Player, Plain),
        b"pdf" => (Document, Pdf, Plain),
        b"ai" => (Project, Pdf, Plain),
        b"psd" | b"psb" => (Project, Picture, Layers),
        b"kra" | b"ora" | b"clip" | b"indd" | b"blend" | b"sketch" | b"xd" | b"fig" | b"procreate" => (Project, Picture, Plain),
        b"afphoto" | b"afdesign" | b"afpub" | b"af" | b"xcf" | b"cdr" | b"eps" | b"prproj" | b"aep" | b"drp" | b"veg"
        | b"c4d" | b"max" | b"ma" | b"mb" | b"skp" | b"dwg" | b"dxf" | b"fbx" | b"obj" | b"stl" | b"3mf" | b"glb" | b"gltf"
        | b"flp" | b"als" => (Project, Details, Plain),
        b"txt" | b"md" | b"csv" | b"json" | b"xml" | b"yaml" | b"yml" | b"toml" | b"ini" | b"log" | b"srt" | b"vtt" | b"html"
        | b"css" | b"js" | b"py" | b"rs" | b"c" | b"cpp" | b"h" | b"java" | b"cs" | b"go" | b"sh" | b"bat" | b"ps1" => {
            (Document, Text, Plain)
        }
        b"doc" | b"docx" | b"xls" | b"xlsx" | b"ppt" | b"pptx" | b"odt" | b"ods" | b"odp" | b"rtf" | b"epub" => {
            (Document, Details, Plain)
        }
        _ => (Other, Details, Plain),
    };
    Format { kind, viewer, nature }
}

/// The type sent with files the web view reads itself.
pub fn mime(extension: &[u8]) -> &'static str {
    match extension.to_ascii_lowercase().as_slice() {
        b"jpg" | b"jpeg" | b"jfif" => "image/jpeg",
        b"png" | b"apng" => "image/png",
        b"gif" => "image/gif",
        b"webp" => "image/webp",
        b"bmp" => "image/bmp",
        b"svg" => "image/svg+xml",
        b"avif" => "image/avif",
        b"ico" => "image/x-icon",
        b"pdf" | b"ai" => "application/pdf",
        b"mp4" | b"m4v" | b"mov" => "video/mp4",
        b"webm" | b"mkv" => "video/webm",
        b"mp3" => "audio/mpeg",
        b"wav" => "audio/wav",
        b"ogg" | b"oga" | b"opus" => "audio/ogg",
        b"flac" => "audio/flac",
        b"m4a" | b"aac" => "audio/mp4",
        _ => "application/octet-stream",
    }
}
