use crate::iir::{
    description::{IDescription, IFnId, IStruct, IStructId},
    func::IFn,
};

#[derive(Clone, Debug)]
pub struct IFnContext<'a> {
    pub func: &'a IFn,
    pub context: &'a IContext<'a>,
}

#[derive(Clone, Debug)]
pub struct IContext<'a> {
    pub description: Option<&'a IDescription>,
}

impl IContext<'_> {
    pub fn empty() -> IContext<'static> {
        IContext { description: None }
    }

    pub fn struct_with_id(&self, id: IStructId) -> &IStruct {
        let Some(description) = self.description else {
            panic!("Should have descriptions when looking up struct");
        };
        description.struct_with_id(id)
    }

    pub fn fn_with_id(&self, id: IFnId) -> &IFn {
        let Some(description) = self.description else {
            panic!("Should have descriptions when looking up fn");
        };
        description.fn_with_id(id)
    }
}
