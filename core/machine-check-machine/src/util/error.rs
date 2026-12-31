use quote::ToTokens;

use crate::wir::WSpan;

#[derive(thiserror::Error, Debug, Clone)]
pub enum ErrorType {
    #[error("{0}")]
    ExpressionParseError(String),
    #[error("Cannot parse module without content")]
    ModuleWithoutContent,

    #[error("Unknown macro")]
    UnknownMacro,
    #[error("{0}")]
    MacroError(String),
    #[error("{0}")]
    MacroParseError(syn::Error),
    #[error("{0} not supported")]
    UnsupportedConstruct(String),
    #[error("{0}")]
    IllegalConstruct(String),
    #[error("Could not infer variable type")]
    InferenceFailure,
    #[error("{0}")]
    IIRConversionError(String),

    #[error("{0}")]
    DescriptionError(String),

    #[error("{0}")]
    CallConversionError(&'static str),
    #[error("Expected {num_params} arguments, got {num_arguments}")]
    WrongNumberOfArguments {
        num_arguments: usize,
        num_params: usize,
    },
    #[error("Unknown call function '{0}'")]
    UnknownCallFunction(String),
    #[error("Undefined variable '{0}'")]
    UndefinedVariable(String),
    #[error("Unknown type '{0}'")]
    UnknownType(String),
    #[error("Not a struct")]
    NotAStruct,
    #[error("No such field '{0}'")]
    NoSuchField(String),
    #[error("Not indexable")]
    NotIndexable,

    #[error("Shadowing generic '{0}'")]
    ShadowingGeneric(String),

    #[error("Machine functions not provided")]
    MissingMachineFns,

    #[error("Expected reference type when dereferencing")]
    ExpectedReferenceType,
}

#[derive(thiserror::Error, Debug, Clone)]
#[error("{ty}")]
pub struct Error {
    pub(crate) ty: ErrorType,
    pub(crate) span: WSpan,
}

impl Error {
    pub fn new(ty: ErrorType, span: WSpan) -> Self {
        Self { ty, span }
    }

    pub fn into_syn_error(self) -> syn::Error {
        syn::Error::new_spanned(
            self.span.syn_delimiters(),
            format!("machine-check: {}", self.ty),
        )
    }

    pub fn span(&self) -> WSpan {
        self.span
    }

    pub fn unsupported_construct(msg: &'static str, span: WSpan) -> Self {
        Self::new(ErrorType::UnsupportedConstruct(String::from(msg)), span)
    }

    pub fn unsupported_syn_construct(msg: &'static str, to_tokens: &impl ToTokens) -> Self {
        Self::unsupported_construct(msg, WSpan::from_syn(to_tokens))
    }
}
