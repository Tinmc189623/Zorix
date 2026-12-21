//! Affine ownership for fixed-size arrays and restricted heap pointers.
use crate::language::{Expr, Param, Statement, Ty};
use std::collections::{HashMap, HashSet};

#[derive(Clone)]
enum Kind {
    Owner { loans: usize, exclusive: bool },
    Shared { owner: String },
    Mutable { owner: String },
    Raw { owner: String },
}
#[derive(Clone)]
struct Binding {
    origin: String,
    length: usize,
    heap: bool,
    live: bool,
    kind: Kind,
}
pub struct Ownership {
    bindings: HashMap<String, Binding>,
    pub live_arrays: HashMap<String, (String, usize)>,
    pub let_arrays: Vec<HashMap<String, (String, usize)>>,
    pub final_owners: HashMap<String, String>,
    pub freed_owners: HashMap<String, String>,
}

pub fn analyze(params: &[Param], statements: &[Statement]) -> Result<Ownership, String> {
    let mut bindings = HashMap::new();
    let mut let_arrays = Vec::new();
    let mut freed_owners = HashMap::new();
    let mut threads = HashSet::new();
    let mut names: HashSet<String> = params.iter().map(|p| p.name.clone()).collect();
    for param in params {
        if let Ty::Array(length) = param.ty {
            bindings.insert(
                param.name.clone(),
                Binding {
                    origin: param.name.clone(),
                    length,
                    heap: false,
                    live: true,
                    kind: Kind::Owner {
                        loans: 0,
                        exclusive: false,
                    },
                },
            );
        }
    }
    for statement in statements {
        match statement {
            Statement::Spawn { name, call } => {
                if !names.insert(name.clone()) {
                    return Err(format!("ownership: duplicate binding {name}"));
                }
                check_bindings_uses(call, &bindings)?;
                let_arrays.push(live_arrays(&bindings));
                threads.insert(name.clone());
                if threads.len() > 32 {
                    return Err("ownership: at most 32 concurrent threads are supported".into());
                }
            }
            Statement::Join { name, thread, .. } => {
                if !names.insert(name.clone()) {
                    return Err(format!("ownership: duplicate binding {name}"));
                }
                if !threads.remove(thread) {
                    return Err(format!(
                        "ownership: unknown or already joined thread {thread}"
                    ));
                }
            }
            Statement::Alloc { name, length } => {
                if !names.insert(name.clone()) {
                    return Err(format!("ownership: duplicate binding {name}"));
                }
                check_bindings_uses(length, &bindings)?;
                let_arrays.push(live_arrays(&bindings));
                // Length zero is the internal marker for a runtime-sized array;
                // fixed array parameter types are restricted to lengths 1..=32.
                bindings.insert(
                    name.clone(),
                    Binding {
                        origin: name.clone(),
                        length: 0,
                        heap: true,
                        live: true,
                        kind: Kind::Owner {
                            loans: 0,
                            exclusive: false,
                        },
                    },
                );
            }
            Statement::Free { name } => {
                let binding = bindings
                    .get_mut(name)
                    .ok_or_else(|| format!("ownership: unknown heap owner {name}"))?;
                if !binding.live {
                    return Err(format!("ownership: {name} is no longer live"));
                }
                if !binding.heap {
                    return Err(format!("ownership: cannot free non-heap owner {name}"));
                }
                match binding.kind {
                    Kind::Owner {
                        loans: 0,
                        exclusive: false,
                    } => {}
                    Kind::Owner { .. } => {
                        return Err(format!(
                            "ownership: cannot free {name} while a borrow is active"
                        ))
                    }
                    _ => return Err(format!("ownership: cannot free borrow {name}")),
                }
                binding.live = false;
                freed_owners.insert(binding.origin.clone(), name.clone());
            }
            Statement::Let { name, value, .. } => {
                if names.contains(name) {
                    return Err(format!("ownership: duplicate binding {name}"));
                }
                check_bindings_uses(value, &bindings)?;
                let_arrays.push(live_arrays(&bindings));
                names.insert(name.clone());
            }
            Statement::Assign { value, .. } => {
                check_bindings_uses(value, &bindings)?;
                let_arrays.push(live_arrays(&bindings));
            }
            Statement::Store { name, index, value } => {
                let binding = bindings
                    .get(name)
                    .ok_or_else(|| format!("ownership: unknown array {name}"))?;
                if !binding.live {
                    return Err(format!("ownership: use of moved or ended binding {name}"));
                }
                match binding.kind {
                    Kind::Owner {
                        loans: 0,
                        exclusive: false,
                    }
                    | Kind::Mutable { .. }
                    | Kind::Raw { .. } => {}
                    Kind::Owner { .. } => {
                        return Err(format!(
                            "ownership: cannot write {name} while a borrow is active"
                        ))
                    }
                    Kind::Shared { .. } => {
                        return Err(format!(
                            "ownership: cannot write through shared borrow {name}"
                        ))
                    }
                }
                check_bindings_uses(index, &bindings)?;
                check_bindings_uses(value, &bindings)?;
                let_arrays.push(live_arrays(&bindings));
            }
            Statement::Move { from, to }
            | Statement::Heap { from, to }
            | Statement::Raw { from, to }
            | Statement::Borrow { from, to }
            | Statement::BorrowMut { from, to } => {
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
                let (loans, exclusive) = match source.kind {
                    Kind::Owner { loans, exclusive } => (loans, exclusive),
                    Kind::Shared { .. } | Kind::Mutable { .. } | Kind::Raw { .. } => {
                        return Err(format!("ownership: {from} is a borrow, not an owner"))
                    }
                };
                if exclusive {
                    return Err(format!(
                        "ownership: cannot use {from} while a mutable borrow is active"
                    ));
                }
                if matches!(statement, Statement::Raw { .. }) && !source.heap {
                    return Err(format!(
                        "ownership: raw pointer requires a heap owner: {from}"
                    ));
                }
                if matches!(statement, Statement::Heap { .. }) && source.heap {
                    return Err(format!("ownership: {from} is already heap allocated"));
                }
                match statement {
                    Statement::Move { .. } | Statement::Heap { .. } => {
                        if loans != 0 {
                            return Err(format!(
                                "ownership: cannot move {from} while shared borrows are active"
                            ));
                        }
                        bindings.get_mut(from).expect("known binding").live = false;
                        bindings.insert(
                            to.clone(),
                            Binding {
                                kind: Kind::Owner {
                                    loans: 0,
                                    exclusive: false,
                                },
                                heap: source.heap || matches!(statement, Statement::Heap { .. }),
                                ..source
                            },
                        );
                    }
                    Statement::Borrow { .. } => {
                        bindings.get_mut(from).expect("known binding").kind = Kind::Owner {
                            loans: loans + 1,
                            exclusive: false,
                        };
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
                    Statement::BorrowMut { .. } | Statement::Raw { .. } => {
                        if loans != 0 {
                            return Err(format!("ownership: cannot mutably borrow {from} while shared borrows are active"));
                        }
                        bindings.get_mut(from).expect("known binding").kind = Kind::Owner {
                            loans: 0,
                            exclusive: true,
                        };
                        bindings.insert(
                            to.clone(),
                            Binding {
                                kind: if matches!(statement, Statement::Raw { .. }) {
                                    Kind::Raw {
                                        owner: from.clone(),
                                    }
                                } else {
                                    Kind::Mutable {
                                        owner: from.clone(),
                                    }
                                },
                                ..source
                            },
                        );
                    }
                    Statement::End { .. }
                    | Statement::Spawn { .. }
                    | Statement::Join { .. }
                    | Statement::Alloc { .. }
                    | Statement::Free { .. }
                    | Statement::Let { .. }
                    | Statement::Assign { .. }
                    | Statement::Store { .. } => {
                        unreachable!()
                    }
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
                let (owner, mutable) = match binding.kind {
                    Kind::Shared { owner } => (owner, false),
                    Kind::Mutable { owner } | Kind::Raw { owner } => (owner, true),
                    Kind::Owner { .. } => return Err(format!("ownership: {name} is not a borrow")),
                };
                bindings.get_mut(name).expect("known binding").live = false;
                let owner_binding = bindings
                    .get_mut(&owner)
                    .ok_or("ownership: internal missing owner")?;
                match &mut owner_binding.kind {
                    Kind::Owner { loans, exclusive } if !mutable && *loans > 0 && !*exclusive => {
                        *loans -= 1
                    }
                    Kind::Owner {
                        loans: 0,
                        exclusive,
                    } if mutable && *exclusive => *exclusive = false,
                    _ => return Err("ownership: internal loan mismatch".into()),
                }
            }
        }
    }
    if !threads.is_empty() {
        return Err("ownership: every spawned thread must be joined".into());
    }
    let live_arrays = live_arrays(&bindings);
    let final_owners = bindings
        .iter()
        .filter_map(|(name, b)| {
            if b.live && matches!(b.kind, Kind::Owner { .. }) {
                Some((b.origin.clone(), name.clone()))
            } else {
                None
            }
        })
        .collect();
    Ok(Ownership {
        bindings,
        live_arrays,
        let_arrays,
        final_owners,
        freed_owners,
    })
}

fn live_arrays(bindings: &HashMap<String, Binding>) -> HashMap<String, (String, usize)> {
    bindings
        .iter()
        .filter(|(_, b)| b.live)
        .map(|(name, b)| (name.clone(), (b.origin.clone(), b.length)))
        .collect()
}

pub fn check_uses(expr: &Expr, ownership: &Ownership) -> Result<(), String> {
    check_bindings_uses(expr, &ownership.bindings)
}

fn check_bindings_uses(expr: &Expr, bindings: &HashMap<String, Binding>) -> Result<(), String> {
    match expr {
        Expr::Index(name, index) | Expr::FinalIndex(name, index) => {
            if let Some(binding) = bindings.get(name) {
                if !binding.live {
                    return Err(format!("ownership: use of moved or ended binding {name}"));
                }
                if matches!(
                    binding.kind,
                    Kind::Owner {
                        exclusive: true,
                        ..
                    }
                ) {
                    return Err(format!(
                        "ownership: cannot use {name} while a mutable borrow is active"
                    ));
                }
            }
            check_bindings_uses(index, bindings)
        }
        Expr::Not(inner) => check_bindings_uses(inner, bindings),
        Expr::Bin(_, left, right) => {
            check_bindings_uses(left, bindings)?;
            check_bindings_uses(right, bindings)
        }
        Expr::If(cond, left, right) => {
            check_bindings_uses(cond, bindings)?;
            check_bindings_uses(left, bindings)?;
            check_bindings_uses(right, bindings)
        }
        Expr::Call(_, args) => {
            for arg in args {
                check_bindings_uses(arg, bindings)?;
            }
            Ok(())
        }
        Expr::Num(_) | Expr::Bool(_) | Expr::Var(_) => Ok(()),
    }
}
