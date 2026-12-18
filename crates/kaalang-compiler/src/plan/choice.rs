//! Builds a choice's nested lowering.

use crate::model::{Branch, ExecutionPlan, Join};

pub(crate) fn dispatch(index: usize, branches: Vec<Branch>, joins: Vec<Join>) -> ExecutionPlan {
    ExecutionPlan::Choice {
        index,
        branches,
        joins,
    }
}
