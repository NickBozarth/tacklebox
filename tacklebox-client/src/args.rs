use std::{ffi::OsString, path::PathBuf};

use thiserror::Error;
use clap::Parser;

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
    message: Option<OsString>,

    // Defines the operation performed on the selected buffer (Encrypt, Decrypt)
    #[arg(short, long)]
    direction: String,

    // Defines where the program looks for the serial connection
    #[arg(long)]
    dev_path: Option<PathBuf>
}

enum CryptoDireciton {
    Encrypt,
    Decrypt,
}

impl TryFrom<String> for CryptoDireciton {
    type Error = ArgParseError;

    fn try_from(s: String) -> Result<Self, Self::Error> {
        match s.to_lowercase().as_str() {
            "encrypt"
            | "e" => Ok(Self::Encrypt),
            "decrypt"
            | "d" => Ok(Self::Decrypt),

            _ => Err(ArgParseError::CryptoDireciton(s))
        }
    }
}

pub enum ParsedArgsType {
    FileToFile(PathBuf, PathBuf),
    Message(OsString),
}

pub struct ParsedArgs {
    pub ty: ParsedArgsType,
    pub direction: CryptoDireciton,
    pub dev_path: PathBuf
}

impl TryFrom<Args> for ParsedArgs {
    type Error = ArgParseError;

    fn try_from(args: Args) -> Result<Self, Self::Error> {
        let Args {
            input,
            output,
            message,
            direction,
            dev_path
        } = args;

        let direction = direction.try_into()?;
        let dev_path = dev_path.unwrap_or(PathBuf::from("/dev/ttyACM0"));

        match (input, output, message) {
            (None, None, None) => Err(ArgParseError::NoOptionsSelected),

            (_, Some(_), Some(_))
            | (Some(_), _, Some(_)) => Err(ArgParseError::FileAndMessageProvided),

            (Some(input), Some(output), None) => Ok(Self {
                ty: ParsedArgsType::FileToFile(input, output),
                direction,
                dev_path
            }),

            (i, o, None) => Err(ArgParseError::UnprovidedFile(
                i.unwrap_or(PathBuf::from("Not Provided")),
                o.unwrap_or(PathBuf::from("Not Provided"))
            )),

            (None, None, Some(message)) => Ok(ParsedArgs {
                ty: ParsedArgsType::Message(message),
                direction,
                dev_path
            }),
        }
    }
}
