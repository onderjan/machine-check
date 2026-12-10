use quote::ToTokens;

use crate::wir::WSpan;

#[derive(thiserror::Error, Debug, Clone)]
pub enum ErrorType {
    #[error("machine-check: {0}")]
    ExpressionParseError(String),
    #[error("machine-check: Cannot parse module without content")]
    ModuleWithoutContent,

    #[error("machine-check error: Unknown macro")]
    UnknownMacro,
    #[error("{0}")]
    MacroError(String),
    #[error("{0}")]
    MacroParseError(syn::Error),
    #[error("machine-check: {0} not supported")]
    UnsupportedConstruct(String),
    #[error("machine-check: {0}")]
    IllegalConstruct(String),
    #[error("machine-check: Could not infer variable type")]
    InferenceFailure,
    #[error("machine-check: {0}")]
    IIRConversionError(String),

    #[error("machine-check: {0}")]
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
    #[error("Not a struct")]
    NotAStruct,
    #[error("No such field '{0}'")]
    NoSuchField(String),
    #[error("Not indexable")]
    NotIndexable,

    #[error("Shadowing generic '{0}'")]
    ShadowingGeneric(String),

    #[error("No machines provided, one expected")]
    NoMachine,
    #[error("Multiple machines provided, one expected")]
    MultipleMachines,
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
        syn::Error::new_spanned(self.span.syn_delimiters(), self.ty.to_string())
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
