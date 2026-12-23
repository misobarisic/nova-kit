//! Files that belong to the user, read through Android's document providers.
//!
//! [`Documents`] drives a rendered `{Prefix}Documents`
//! ([`java::Names::documents`](crate::java::Names::documents)): one file or a
//! whole folder that the user picks, the system's list of videos, and a video
//! that another application asks to open. There is only read access, and no
//! storage permission is needed except for the list of videos.
//!
//! An address is a `content://` one. Most calls are answered by another
//! application, which can take its time, and the `pick` and `ask` calls wait for
//! the user: except for [`Documents::has_opened`], never make one on a thread
//! that draws. Without Android every call fails.

/// Why nothing was read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    /// The user has not given access, or took it back.
    NoPermission,
    /// It is not there, or its storage is not connected.
    NotFound,
    Other,
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Failure::NoPermission => "no permission to read it",
            Failure::NotFound => "not found",
            Failure::Other => "it cannot be read",
        })
    }
}

impl std::error::Error for Failure {}

impl Failure {
    /// The codes of `Documents.java`; the others are not failures.
    fn from_code(code: i32) -> Self {
        match code {
            2 => Failure::NoPermission,
            3 => Failure::NotFound,
            _ => Failure::Other,
        }
    }
}

/// What the user answered to a picker.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Picked {
    Document {
        address: String,
        /// The provider's name for it; may be empty.
        name: String,
    },
    Cancelled,
    /// The device has no picker for this, as many TV boxes.
    Unavailable,
}

impl Picked {
    #[cfg_attr(not(feature = "jni"), allow(dead_code))]
    fn from_words(words: Vec<String>) -> Self {
        let mut words = words.into_iter();
        match (words.next().as_deref(), words.next()) {
            (Some("picked"), Some(address)) => Picked::Document {
                address,
                name: words.next().unwrap_or_default(),
            },
            (Some("cancelled"), _) => Picked::Cancelled,
            _ => Picked::Unavailable,
        }
    }
}

/// Something in a folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Child {
    /// The provider's name for it inside its tree, which may be anything.
    pub id: String,
    pub name: String,
    pub is_dir: bool,
    pub size: Option<u64>,
    /// Milliseconds since 1970.
    pub modified: Option<i64>,
}

/// A video the system knows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Video {
    pub address: String,
    pub name: String,
    /// Its folder on the volume, `Movies/Old`; empty for the volume's root.
    pub folder: String,
    /// `external_primary`, or a card's identifier in lower case.
    pub volume: String,
    pub size: Option<u64>,
    /// Milliseconds since 1970.
    pub modified: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listing<T> {
    pub rows: Vec<T>,
    /// False when the provider had more than it gave: a missing row does not
    /// mean that the file is gone.
    pub complete: bool,
}

/// What another application asked to open. It says all of this itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Opened {
    pub address: String,
    /// Empty when unknown.
    pub mime: String,
    /// May be empty.
    pub name: String,
}

/// A documents class.
pub struct Documents {
    #[cfg_attr(not(feature = "jni"), allow(dead_code))]
    class: crate::JavaClass,
}

impl Documents {
    /// `class` is the dotted name of the rendered class.
    pub const fn new(class: &'static str) -> Self {
        Self {
            class: crate::JavaClass::new(class),
        }
    }

    /// The address of a file inside a picked folder, for [`open`](Self::open).
    pub fn address(tree: &str, id: &str) -> String {
        let mut address = format!("{}/document/", tree.trim_end_matches('/'));
        for byte in id.bytes() {
            // What android.net.Uri.encode leaves alone.
            if byte.is_ascii_alphanumeric() || b"_-!.~'()*".contains(&byte) {
                address.push(byte as char);
            } else {
                address.push_str(&format!("%{byte:02X}"));
            }
        }
        address
    }
}

#[cfg(not(feature = "jni"))]
impl Documents {
    #[cfg(unix)]
    pub fn open(&self, _address: &str) -> Result<std::os::fd::OwnedFd, Failure> {
        let _ = &self.class;
        Err(Failure::Other)
    }

    pub fn pick_file(&self, _types: &[&str]) -> Picked {
        Picked::Unavailable
    }

    pub fn pick_folder(&self, _near: Option<&str>) -> Picked {
        Picked::Unavailable
    }

    pub fn can_read(&self, _address: &str) -> bool {
        false
    }

    pub fn release(&self, _address: &str) {}

    pub fn children(&self, _tree: &str, _parent: Option<&str>) -> Result<Listing<Child>, Failure> {
        Err(Failure::Other)
    }

    pub fn can_read_videos(&self) -> bool {
        false
    }

    pub fn ask_for_videos(&self) -> bool {
        false
    }

    pub fn videos(&self) -> Result<Listing<Video>, Failure> {
        Err(Failure::Other)
    }

    pub fn has_opened(&self) -> bool {
        false
    }

    pub fn take_opened(&self) -> Option<Opened> {
        None
    }
}

#[cfg(feature = "jni")]
impl Documents {
    /// A new descriptor for reading. It can be a pipe, which cannot seek.
    #[cfg(unix)]
    pub fn open(&self, address: &str) -> Result<std::os::fd::OwnedFd, Failure> {
        use std::os::fd::FromRawFd;
        let code = self
            .class
            .with(|env, context, class| {
                let address = env.new_string(address)?;
                env.call_static_method(
                    class,
                    "open",
                    "(Landroid/content/Context;Ljava/lang/String;)I",
                    &[context.into(), (&address).into()],
                )?
                .i()
            })
            .ok_or(Failure::Other)?;
        if code < 0 {
            return Err(Failure::from_code(-code));
        }
        // SAFETY: Java detached the descriptor and hands it over.
        Ok(unsafe { std::os::fd::OwnedFd::from_raw_fd(code) })
    }

    /// Let the user pick one file of the MIME `types`, all when empty. Read
    /// access lasts until the next pick.
    pub fn pick_file(&self, types: &[&str]) -> Picked {
        self.class
            .with(|env, context, class| {
                let array = env.new_object_array(
                    types.len() as i32,
                    "java/lang/String",
                    jni::objects::JObject::null(),
                )?;
                for (at, name) in types.iter().enumerate() {
                    let name = env.new_string(name)?;
                    env.set_object_array_element(&array, at as i32, &name)?;
                    env.delete_local_ref(name)?;
                }
                let answer = env
                    .call_static_method(
                        class,
                        "pickFile",
                        "(Landroid/content/Context;[Ljava/lang/String;)[Ljava/lang/String;",
                        &[context.into(), (&array).into()],
                    )?
                    .l()?;
                words(env, answer)
            })
            .flatten()
            .map_or(Picked::Unavailable, Picked::from_words)
    }

    /// Let the user pick a folder. Read access lasts, also over a restart,
    /// until [`release`](Self::release). The picker starts in `near`, a folder
    /// picked before.
    pub fn pick_folder(&self, near: Option<&str>) -> Picked {
        self.class
            .with(|env, context, class| {
                let near = match near {
                    Some(near) => env.new_string(near)?.into(),
                    None => jni::objects::JObject::null(),
                };
                let answer = env
                    .call_static_method(
                        class,
                        "pickFolder",
                        "(Landroid/content/Context;Ljava/lang/String;)[Ljava/lang/String;",
                        &[context.into(), (&near).into()],
                    )?
                    .l()?;
                words(env, answer)
            })
            .flatten()
            .map_or(Picked::Unavailable, Picked::from_words)
    }

    /// Whether the user's permission for a picked folder still stands.
    pub fn can_read(&self, address: &str) -> bool {
        self.class
            .with(|env, context, class| {
                let address = env.new_string(address)?;
                env.call_static_method(
                    class,
                    "canRead",
                    "(Landroid/content/Context;Ljava/lang/String;)Z",
                    &[context.into(), (&address).into()],
                )?
                .z()
            })
            .unwrap_or(false)
    }

    /// Give back the access to a picked folder.
    pub fn release(&self, address: &str) {
        self.class.with(|env, context, class| {
            let address = env.new_string(address)?;
            env.call_static_method(
                class,
                "release",
                "(Landroid/content/Context;Ljava/lang/String;)V",
                &[context.into(), (&address).into()],
            )?;
            Ok(())
        });
    }

    /// What is in the folder `parent` of a picked `tree`, or in the picked
    /// folder itself.
    pub fn children(&self, tree: &str, parent: Option<&str>) -> Result<Listing<Child>, Failure> {
        let bytes = self.class.with(|env, context, class| {
            let tree = env.new_string(tree)?;
            let parent = match parent {
                Some(parent) => env.new_string(parent)?.into(),
                None => jni::objects::JObject::null(),
            };
            let rows = env
                .call_static_method(
                    class,
                    "children",
                    "(Landroid/content/Context;Ljava/lang/String;Ljava/lang/String;)[B",
                    &[context.into(), (&tree).into(), (&parent).into()],
                )?
                .l()?;
            env.convert_byte_array(jni::objects::JByteArray::from(rows))
        });
        listing(&bytes.ok_or(Failure::Other)?, child)
    }

    /// Whether the user allows the list of videos. Never asks.
    pub fn can_read_videos(&self) -> bool {
        self.ask("canReadVideos")
    }

    /// Ask the user for the list of videos. Returns whether it is allowed.
    pub fn ask_for_videos(&self) -> bool {
        self.ask("askForVideos")
    }

    /// Every video on the device and its cards that the system knows.
    pub fn videos(&self) -> Result<Listing<Video>, Failure> {
        let bytes = self.class.with(|env, context, class| {
            let rows = env
                .call_static_method(
                    class,
                    "videos",
                    "(Landroid/content/Context;)[B",
                    &[context.into()],
                )?
                .l()?;
            env.convert_byte_array(jni::objects::JByteArray::from(rows))
        });
        listing(&bytes.ok_or(Failure::Other)?, video)
    }

    /// Whether another application asked to open something. Quick enough for a
    /// thread that draws.
    pub fn has_opened(&self) -> bool {
        self.class
            .with(|env, _, class| env.call_static_method(class, "hasOpened", "()Z", &[])?.z())
            .unwrap_or(false)
    }

    /// The last request to open something, once. Whatever it says is a claim.
    pub fn take_opened(&self) -> Option<Opened> {
        let mut words = self
            .class
            .with(|env, context, class| {
                let request = env
                    .call_static_method(
                        class,
                        "takeOpened",
                        "(Landroid/content/Context;)[Ljava/lang/String;",
                        &[context.into()],
                    )?
                    .l()?;
                words(env, request)
            })
            .flatten()?
            .into_iter();
        Some(Opened {
            address: words.next()?,
            mime: words.next()?,
            name: words.next()?,
        })
    }

    fn ask(&self, method: &str) -> bool {
        self.class
            .with(|env, context, class| {
                env.call_static_method(
                    class,
                    method,
                    "(Landroid/content/Context;)Z",
                    &[context.into()],
                )?
                .z()
            })
            .unwrap_or(false)
    }
}

/// A `String[]`, `None` for null; a null element is empty.
#[cfg(feature = "jni")]
fn words(
    env: &mut jni::JNIEnv,
    array: jni::objects::JObject,
) -> jni::errors::Result<Option<Vec<String>>> {
    if array.is_null() {
        return Ok(None);
    }
    let array = jni::objects::JObjectArray::from(array);
    let count = env.get_array_length(&array)?;
    let mut words = Vec::new();
    for at in 0..count {
        let word = env.get_object_array_element(&array, at)?;
        words.push(if word.is_null() {
            String::new()
        } else {
            env.get_string(&word.into())?.into()
        });
    }
    Ok(Some(words))
}

/// One row of `Documents.java`: a folder or not, two numbers and four texts.
struct Row {
    is_dir: bool,
    size: Option<u64>,
    modified: Option<i64>,
    texts: [String; 4],
}

#[cfg_attr(not(feature = "jni"), allow(dead_code))]
fn listing<T>(bytes: &[u8], make: fn(Row) -> T) -> Result<Listing<T>, Failure> {
    let (&code, mut rest) = bytes.split_last().ok_or(Failure::Other)?;
    if code > 1 {
        return Err(Failure::from_code(code.into()));
    }
    let mut rows = Vec::new();
    while !rest.is_empty() {
        rows.push(make(row(&mut rest).ok_or(Failure::Other)?));
    }
    Ok(Listing {
        rows,
        complete: code == 0,
    })
}

fn row(bytes: &mut &[u8]) -> Option<Row> {
    fn number(bytes: &mut &[u8]) -> Option<i64> {
        let (number, rest) = bytes.split_first_chunk()?;
        *bytes = rest;
        Some(i64::from_be_bytes(*number))
    }
    fn text(bytes: &mut &[u8]) -> Option<String> {
        let (length, rest) = bytes.split_first_chunk()?;
        let (text, rest) = rest.split_at_checked(u32::from_be_bytes(*length) as usize)?;
        *bytes = rest;
        Some(String::from_utf8_lossy(text).into_owned())
    }
    let (&is_dir, rest) = bytes.split_first()?;
    *bytes = rest;
    Some(Row {
        is_dir: is_dir != 0,
        size: u64::try_from(number(bytes)?).ok(),
        modified: Some(number(bytes)?).filter(|time| *time >= 0),
        texts: [text(bytes)?, text(bytes)?, text(bytes)?, text(bytes)?],
    })
}

#[cfg_attr(not(feature = "jni"), allow(dead_code))]
fn child(row: Row) -> Child {
    let [id, name, ..] = row.texts;
    Child {
        id,
        name,
        is_dir: row.is_dir,
        size: row.size,
        modified: row.modified,
    }
}

#[cfg_attr(not(feature = "jni"), allow(dead_code))]
fn video(row: Row) -> Video {
    let [address, name, folder, volume] = row.texts;
    // Before API 29 there is only the whole path.
    let (volume, folder) = if volume.is_empty() {
        place_of(&folder)
    } else {
        (volume, folder)
    };
    Video {
        address,
        name,
        folder: folder.trim_matches('/').to_owned(),
        volume,
        size: row.size,
        modified: row.modified,
    }
}

/// The volume and the folder of a file from its path.
fn place_of(path: &str) -> (String, String) {
    const PRIMARY: &str = "external_primary";
    let folder = path.rsplit_once('/').map_or("", |(folder, _)| folder);
    let Some(rest) = folder.strip_prefix("/storage/") else {
        let rest = folder.strip_prefix("/sdcard").unwrap_or(folder);
        return (PRIMARY.into(), rest.into());
    };
    let (volume, rest) = rest.split_once('/').unwrap_or((rest, ""));
    if volume == "emulated" {
        // The user's number comes first.
        let rest = rest.split_once('/').map_or("", |(_, rest)| rest);
        return (PRIMARY.into(), rest.into());
    }
    (volume.to_lowercase(), rest.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn encoded(is_dir: bool, size: i64, modified: i64, texts: [&str; 4]) -> Vec<u8> {
        let mut bytes = vec![u8::from(is_dir)];
        bytes.extend(size.to_be_bytes());
        bytes.extend(modified.to_be_bytes());
        for text in texts {
            bytes.extend((text.len() as u32).to_be_bytes());
            bytes.extend(text.as_bytes());
        }
        bytes
    }

    #[test]
    fn rows_are_decoded_with_what_the_provider_left_out() {
        let mut bytes = encoded(true, -1, -1, ["primary:Movies/Š", "Š", "", ""]);
        bytes.extend(encoded(
            false,
            5_000_000_000,
            1_700_000_000_000,
            ["7", "a.mkv", "", ""],
        ));
        bytes.push(0);
        let listing_ = listing(&bytes, child).unwrap();
        assert!(listing_.complete);
        assert_eq!(
            listing_.rows,
            [
                Child {
                    id: "primary:Movies/Š".into(),
                    name: "Š".into(),
                    is_dir: true,
                    size: None,
                    modified: None,
                },
                Child {
                    id: "7".into(),
                    name: "a.mkv".into(),
                    is_dir: false,
                    size: Some(5_000_000_000),
                    modified: Some(1_700_000_000_000),
                },
            ]
        );
        *bytes.last_mut().unwrap() = 1;
        assert!(!listing(&bytes, child).unwrap().complete);
    }

    #[test]
    fn a_failure_is_not_an_empty_folder() {
        assert_eq!(listing(&[0], child).unwrap().rows, []);
        assert_eq!(listing(&[2], child), Err(Failure::NoPermission));
        assert_eq!(listing(&[3], child), Err(Failure::NotFound));
        assert_eq!(listing(&[4], child), Err(Failure::Other));
        assert_eq!(listing(&[], child), Err(Failure::Other));
        // A failure in the middle keeps no half of a folder.
        let mut bytes = encoded(false, 1, 1, ["1", "a", "", ""]);
        bytes.push(2);
        assert_eq!(listing(&bytes, child), Err(Failure::NoPermission));
        // Cut short, at every place.
        for end in 1..bytes.len() - 1 {
            let mut cut = bytes[..end].to_vec();
            cut.push(0);
            assert_eq!(listing(&cut, child), Err(Failure::Other), "{end}");
        }
    }

    #[test]
    fn a_video_has_its_volume_and_folder_on_every_android() {
        let place = |folder: &str, volume: &str| {
            let mut bytes = encoded(false, 1, 1, ["content://media/1", "a.mkv", folder, volume]);
            bytes.push(0);
            let video = listing(&bytes, video).unwrap().rows.remove(0);
            (video.volume, video.folder)
        };
        let is = |volume: &str, folder: &str| (volume.to_owned(), folder.to_owned());
        assert_eq!(
            place("Movies/Old/", "external_primary"),
            is("external_primary", "Movies/Old")
        );
        assert_eq!(place("/", "12ab-34cd"), is("12ab-34cd", ""));
        assert_eq!(
            place("/storage/emulated/0/Movies/Old/a.mkv", ""),
            is("external_primary", "Movies/Old")
        );
        assert_eq!(
            place("/storage/emulated/0/a.mkv", ""),
            is("external_primary", "")
        );
        assert_eq!(
            place("/storage/12AB-34CD/TV/a.mkv", ""),
            is("12ab-34cd", "TV")
        );
        assert_eq!(place("/storage/12AB-34CD/a.mkv", ""), is("12ab-34cd", ""));
        assert_eq!(
            place("/sdcard/Movies/a.mkv", ""),
            is("external_primary", "Movies")
        );
    }

    #[test]
    fn an_answer_of_the_picker() {
        let words =
            |words: &[&str]| Picked::from_words(words.iter().copied().map(String::from).collect());
        assert_eq!(
            words(&["picked", "content://a/tree/b", "Movies"]),
            Picked::Document {
                address: "content://a/tree/b".into(),
                name: "Movies".into(),
            }
        );
        assert_eq!(words(&["cancelled"]), Picked::Cancelled);
        assert_eq!(words(&["unavailable"]), Picked::Unavailable);
        assert_eq!(words(&["picked"]), Picked::Unavailable);
        assert_eq!(words(&[]), Picked::Unavailable);
    }

    #[test]
    fn the_address_of_a_file_in_a_folder() {
        assert_eq!(
            Documents::address(
                "content://com.android.externalstorage.documents/tree/primary%3AMovies",
                "primary:Movies/A b's Š.mkv"
            ),
            "content://com.android.externalstorage.documents/tree/primary%3AMovies\
             /document/primary%3AMovies%2FA%20b's%20%C5%A0.mkv"
        );
    }
}
