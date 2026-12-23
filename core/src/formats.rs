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
    /// The web view shows the file itself.
    Native,
    /// `preview::view` turns it into a picture first.
    Converted,
    /// Video and sound.
    Player,
    Pdf,
    Text,
    /// Nothing to show beyond the system's thumbnail and the file's details.
    Details,
}

pub fn of(extension: &[u8]) -> (Kind, Viewer) {
    use {Kind::*, Viewer::*};
    let ext = extension.to_ascii_lowercase();
    match ext.as_slice() {
        b"jpg" | b"jpeg" | b"jfif" | b"png" | b"apng" | b"gif" | b"webp" | b"bmp" | b"svg" | b"avif" | b"ico" => (Image, Native),
        b"tif" | b"tiff" | b"tga" | b"exr" | b"hdr" | b"qoi" | b"dds" | b"jxl" | b"jp2" | b"j2k" | b"heic" | b"heif" => {
            (Image, Converted)
        }
        b"dng" | b"nef" | b"nrw" | b"cr2" | b"arw" | b"sr2" | b"pef" | b"rw2" | b"orf" | b"raf" | b"srw" | b"cr3" => {
            (Image, Converted)
        }
        b"mp4" | b"m4v" | b"mkv" | b"webm" | b"mov" | b"avi" | b"wmv" | b"flv" | b"mpg" | b"mpeg" | b"m2ts" | b"mts" | b"ts"
        | b"vob" | b"ogv" | b"3gp" | b"mxf" | b"asf" | b"divx" | b"rmvb" => (Video, Player),
        b"mp3" | b"wav" | b"ogg" | b"oga" | b"opus" | b"flac" | b"m4a" | b"aac" | b"wma" | b"aif" | b"aiff" | b"alac"
        | b"ape" | b"mka" | b"ac3" | b"dts" => (Audio, Player),
        b"pdf" => (Document, Pdf),
        b"ai" => (Project, Pdf),
        b"psd" | b"psb" | b"kra" | b"ora" | b"clip" | b"indd" | b"blend" | b"sketch" | b"xd" | b"fig" | b"procreate" => {
            (Project, Converted)
        }
        b"afphoto" | b"afdesign" | b"afpub" | b"af" | b"xcf" | b"cdr" | b"eps" | b"prproj" | b"aep" | b"drp" | b"veg"
        | b"c4d" | b"max" | b"ma" | b"mb" | b"skp" | b"dwg" | b"dxf" | b"fbx" | b"obj" | b"stl" | b"3mf" | b"glb" | b"gltf"
        | b"flp" | b"als" => (Project, Details),
        b"txt" | b"md" | b"csv" | b"json" | b"xml" | b"yaml" | b"yml" | b"toml" | b"ini" | b"log" | b"srt" | b"vtt" | b"html"
        | b"css" | b"js" | b"py" | b"rs" | b"c" | b"cpp" | b"h" | b"java" | b"cs" | b"go" | b"sh" | b"bat" | b"ps1" => {
            (Document, Text)
        }
        b"doc" | b"docx" | b"xls" | b"xlsx" | b"ppt" | b"pptx" | b"odt" | b"ods" | b"odp" | b"rtf" | b"epub" => {
            (Document, Details)
        }
        _ => (Other, Details),
    }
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
