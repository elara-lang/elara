use crate::value::Value;

use super::{ArrayContext, ArrayError, ArrayInvoker, ArrayModule};

impl ArrayModule {
    pub fn call_method(
        &self,
        method: &str,
        context: &mut ArrayContext<'_>,
        receiver: Value,
        args: &[Value],
        invoke: &mut ArrayInvoker<'_>,
    ) -> Result<Value, ArrayError> {
        let mut forwarded = Vec::with_capacity(args.len() + 1);
        forwarded.push(receiver);
        forwarded.extend_from_slice(args);
        match method {
            "push" => self.push(context, &forwarded),
            "pop" => self.pop(&forwarded),
            "insert" => self.insert(context, &forwarded),
            "remove" => self.remove(&forwarded),
            "slice" => self.slice(context, &forwarded),
            "contains" => self.contains(&forwarded),
            "join" => self.join(context, &forwarded, invoke),
            "reverse" => self.reverse(&forwarded),
            "sort" => self.sort(context, &forwarded, invoke),
            "copy" => self.copy(context, &forwarded),
            "clear" => self.clear(&forwarded),
            "concat" => self.concat(context, &forwarded),
            _ => Err(ArrayError::runtime(format!(
                "Attempt to call method '{method}' on array"
            ))),
        }
    }
}
