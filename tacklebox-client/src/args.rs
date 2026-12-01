use std::{ffi::OsString, os::unix::ffi::{OsStrExt, OsStringExt}, path::PathBuf, str::FromStr};

use tacklebox_core::comms::consts::BASE_NONCE_LEN;
use thiserror::Error;
use clap::Parser;
use tokio::{fs::File, io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt}, join, task::{block_in_place, spawn_blocking, yield_now}};

#[derive(Debug, Error)]
pub enum ArgParseError {
    #[error("Failed to parse crypto direction: got ({0})")]
    CryptoDireciton(String),
    #[error("message and file fields cannot be used together")]
    FileAndMessageProvided,
    #[error("In and out must both be set if used: got (in {0}) (out {1})")]
    UnprovidedFile(PathBuf, PathBuf),
    #[error("No options were selected")]
    NoOptionsSelected,
    #[error("Provided nonce len mismatch: got ({0}), expected {1}")]
    NonceLenMismatch(usize, usize),
    #[error("Selected option expected a nonce and none was provided")]
    NonceNotProvided,
    #[error("A nonce was provided when none was needed")]
    NonceNotNeeded,
    #[error("Error when parsing nonce: {0}")]
    UnescapeError(smashquote::UnescapeError),
    #[error("Io error: {0}")]
    Io(tokio::io::Error),
}

#[repr(transparent)]
#[derive(Debug, Clone)]
pub struct EscapedOsString(OsString);

impl EscapedOsString {
    fn new(s: OsString) -> Self {
        Self(s)
    }

    fn try_as_bytes(&self) -> Result<Vec<u8>, ArgParseError> {
        smashquote::unescape_bytes(self.0.as_bytes())
            .map_err(ArgParseError::UnescapeError)
    }

    fn try_as_osstring(&self) -> Result<OsString, ArgParseError> {
        Ok(OsString::from_vec(self.try_as_bytes()?))
    }
}

impl FromStr for EscapedOsString {
    type Err = <OsString as FromStr>::Err;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Ok(Self(<OsString as FromStr>::from_str(s)?))
    }
}


#[derive(Parser)]
#[command(version, about, long_about = None)]
pub struct Args {
    // Path to input file (must be used alongside an output)
    #[arg(short, long)]
    input: Option<PathBuf>,
    // Path to output file (must be used alongside an input)
    #[arg(short, long)]
    output: Option<PathBuf>,
    // Perform crypto on a provided string
    #[arg(short, long)]
    message: Option<EscapedOsString>,

    // Defines the operation performed on the selected buffer (Encrypt, Decrypt)
    #[arg(short, long)]
    direction: String,

    // Define 12 byte nonce used on operation (currently only supported for Decrypt)
    #[arg(long)]
    nonce: Option<EscapedOsString>,

    // Defines where the program looks for the serial connection
    #[arg(long)]
    dev_path: Option<PathBuf>,
}

pub enum CryptoDireciton {
    Encrypt,
    Decrypt(Option<[u8; BASE_NONCE_LEN]>),
}

fn parse_nonce_opt(nonce: Option<EscapedOsString>) -> Result<Option<[u8; BASE_NONCE_LEN]>, ArgParseError> {
    nonce
        .map(|n| {
            let n = n.try_as_bytes()?;
            let len = n.len();
            n.try_into()
                .map_err(|_| ArgParseError::NonceLenMismatch(len, BASE_NONCE_LEN))
        })
        .transpose()
}

fn try_into_direction(s: String, nonce: Option<EscapedOsString>) -> Result<CryptoDireciton, ArgParseError> {
    let nonce = parse_nonce_opt(nonce)?;

    match s.to_lowercase().as_str() {
        "encrypt"
        | "e" => {
            match nonce {
                Some(_) => Err(ArgParseError::NonceNotNeeded),
                None => Ok(CryptoDireciton::Encrypt)
            }
        }
        "decrypt"
        | "d" => {
            Ok(CryptoDireciton::Decrypt(nonce))
        },

        _ => Err(ArgParseError::CryptoDireciton(s))
    }
}

pub enum ParsedArgsType {
    FileToFile(Box<dyn AsyncRead + Unpin>, Box<dyn AsyncWrite + Unpin>),
    Message(OsString),
}

pub struct ParsedArgs {
    pub ty: ParsedArgsType,
    pub direction: CryptoDireciton,
    pub dev_path: PathBuf
}

impl ParsedArgs {
    pub async fn try_from_args(args: Args) -> Result<Self, ArgParseError> {
        let Args {
            input,
            output,
            message,
            direction,
            nonce,
            dev_path
        } = args;

        let direction = try_into_direction(direction, nonce)?;
        let dev_path = dev_path.unwrap_or(PathBuf::from("/dev/ttyACM0"));

        match (input, output, message) {
            (None, None, None) => Err(ArgParseError::NoOptionsSelected),

            (Some(_), _, Some(_))
            | (_, Some(_), Some(_)) => Err(ArgParseError::FileAndMessageProvided),

            (Some(input), output, None) => 
            {
                let input = File::open(input).await
                    .map(Box::new)
                    .map_err(ArgParseError::Io)?;

                let output: Box<dyn AsyncWrite + Unpin> = match output {
                    Some(path) => {
                        File::create(path)
                            .await
                            .map(Box::new)
                            .map_err(ArgParseError::Io)?
                    },
                    None => Box::new(tokio::io::stdout())
                };

                Ok(Self {
                    ty: ParsedArgsType::FileToFile(input, output),
                    direction,
                    dev_path
                })
            },

            (i, o, None) => Err(ArgParseError::UnprovidedFile(
                i.unwrap_or(PathBuf::from("Not Provided")),
                o.unwrap_or(PathBuf::from("Not Provided"))
            )),

            (None, None, Some(message)) => Ok(ParsedArgs {
                ty: ParsedArgsType::Message(message.try_as_osstring()?),
                direction,
                dev_path
            }),
        }
    }
}
