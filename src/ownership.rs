//! Affine ownership for the prototype's fixed-size array parameters.
use crate::language::{Expr, Param, Statement, Ty};
use std::collections::{HashMap, HashSet};

#[derive(Clone)]
enum Kind {
    Owner { loans: usize },
    Shared { owner: String },
}
#[derive(Clone)]
struct Binding {
    origin: String,
    length: usize,
    live: bool,
    kind: Kind,
}
pub struct Ownership {
    bindings: HashMap<String, Binding>,
    pub live_arrays: HashMap<String, (String, usize)>,
}

pub fn analyze(params: &[Param], statements: &[Statement]) -> Result<Ownership, String> {
    let mut bindings = HashMap::new();
    let mut names: HashSet<String> = params.iter().map(|p| p.name.clone()).collect();
    for param in params {
        if let Ty::Array(length) = param.ty {
            bindings.insert(
                param.name.clone(),
                Binding {
                    origin: param.name.clone(),
                    length,
                    live: true,
                    kind: Kind::Owner { loans: 0 },
                },
            );
        }
    }
    for statement in statements {
        match statement {
            Statement::Move { from, to } | Statement::Borrow { from, to } => {
                if !names.insert(to.clone()) {
                    return Err(format!("ownership: duplicate binding {to}"));
                }
                let source = bindings
                    .get(from)
                    .ok_or_else(|| format!("ownership: unknown array owner {from}"))?
                    .clone();
                if !source.live {
                    return Err(format!("ownership: {from} is no longer live"));
                }
                let loans = match source.kind {
                    Kind::Owner { loans } => loans,
                    Kind::Shared { .. } => {
                        return Err(format!("ownership: {from} is a borrow, not an owner"))
                    }
                };
                match statement {
                    Statement::Move { .. } => {
                        if loans != 0 {
                            return Err(format!(
                                "ownership: cannot move {from} while shared borrows are active"
                            ));
                        }
                        bindings.get_mut(from).expect("known binding").live = false;
                        bindings.insert(
                            to.clone(),
                            Binding {
                                kind: Kind::Owner { loans: 0 },
                                ..source
                            },
                        );
                    }
                    Statement::Borrow { .. } => {
                        bindings.get_mut(from).expect("known binding").kind =
                            Kind::Owner { loans: loans + 1 };
                        bindings.insert(
                            to.clone(),
                            Binding {
                                kind: Kind::Shared {
                                    owner: from.clone(),
                                },
                                ..source
                            },
                        );
                    }
                    Statement::End { .. } => unreachable!(),
                }
            }
            Statement::End { name } => {
                let binding = bindings
                    .get(name)
                    .ok_or_else(|| format!("ownership: unknown borrow {name}"))?
                    .clone();
                if !binding.live {
                    return Err(format!("ownership: borrow {name} has ended"));
                }
                let owner = match binding.kind {
                    Kind::Shared { owner } => owner,
                    Kind::Owner { .. } => return Err(format!("ownership: {name} is not a borrow")),
                };
                bindings.get_mut(name).expect("known binding").live = false;
                let owner_binding = bindings
                    .get_mut(&owner)
                    .ok_or("ownership: internal missing owner")?;
                match &mut owner_binding.kind {
                    Kind::Owner { loans } if *loans > 0 => *loans -= 1,
                    _ => return Err("ownership: internal loan mismatch".into()),
                }
            }
        }
    }
    let live_arrays = bindings
        .iter()
        .filter(|(_, b)| b.live)
        .map(|(name, b)| (name.clone(), (b.origin.clone(), b.length)))
        .collect();
    Ok(Ownership {
        bindings,
        live_arrays,
    })
}

pub fn check_uses(expr: &Expr, ownership: &Ownership) -> Result<(), String> {
    match expr {
        Expr::Index(name, index) => {
            if let Some(binding) = ownership.bindings.get(name) {
                if !binding.live {
                    return Err(format!("ownership: use of moved or ended binding {name}"));
                }
            }
            check_uses(index, ownership)
        }
        Expr::Not(inner) => check_uses(inner, ownership),
        Expr::Bin(_, left, right) => {
            check_uses(left, ownership)?;
            check_uses(right, ownership)
        }
        Expr::If(cond, left, right) => {
            check_uses(cond, ownership)?;
            check_uses(left, ownership)?;
            check_uses(right, ownership)
        }
        Expr::Num(_) | Expr::Bool(_) | Expr::Var(_) => Ok(()),
    }
}
