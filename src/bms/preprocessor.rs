// BMS preprocessor for #RANDOM, #IF, #ELSEIF, #ELSE, #ENDIF

use rand::Rng;

pub fn preprocess_bms<R: Rng>(text: &str, rng: &mut R) -> String {
    let mut output = Vec::new();

    // Stack frame for conditional compilation
    struct BranchState {
        random_val: Option<i64>, // Current active random value for this scope
        outer_active: bool,     // Whether parent branches were active
        any_matched: bool,      // Whether any IF/ELSEIF matched so far in this level
        is_active: bool,        // Whether current block is being emitted
    }

    let mut stack: Vec<BranchState> = Vec::new();

    for line in text.lines() {
        let trimmed = line.trim_start();

        if trimmed.starts_with('#') {
            let upper = trimmed.to_ascii_uppercase();
            let mut parts = upper.split_whitespace();
            let cmd = parts.next().unwrap_or("");

            match cmd {
                "#RANDOM" => {
                    let outer_active = stack.last().map(|s| s.is_active).unwrap_or(true);
                    let val = if outer_active {
                        if let Some(arg) = parts.next() {
                            if let Ok(n) = arg.parse::<i64>() {
                                if n >= 1 {
                                    Some(rng.gen_range(1..=n))
                                } else {
                                    None
                                }
                            } else {
                                None
                            }
                        } else {
                            None
                        }
                    } else {
                        None
                    };

                    // Push a new context that holds the random value, initially active if outer_active
                    stack.push(BranchState {
                        random_val: val,
                        outer_active,
                        any_matched: false,
                        is_active: outer_active,
                    });
                    continue;
                }
                "#IF" => {
                    let target: Option<i64> = parts.next().and_then(|s| s.parse::<i64>().ok());
                    let (outer_active, curr_rand) = if let Some(top) = stack.last() {
                        (top.outer_active, top.random_val)
                    } else {
                        (true, None)
                    };

                    let matched = outer_active && curr_rand.is_some() && curr_rand == target;
                    if let Some(top) = stack.last_mut() {
                        top.any_matched = matched;
                        top.is_active = matched;
                    }
                    continue;
                }
                "#ELSEIF" => {
                    let target: Option<i64> = parts.next().and_then(|s| s.parse::<i64>().ok());
                    if let Some(top) = stack.last_mut() {
                        if top.outer_active && !top.any_matched && top.random_val == target {
                            top.any_matched = true;
                            top.is_active = true;
                        } else {
                            top.is_active = false;
                        }
                    }
                    continue;
                }
                "#ELSE" => {
                    if let Some(top) = stack.last_mut() {
                        if top.outer_active && !top.any_matched {
                            top.any_matched = true;
                            top.is_active = true;
                        } else {
                            top.is_active = false;
                        }
                    }
                    continue;
                }
                "#ENDIF" => {
                    if let Some(mut top) = stack.pop() {
                        // After ENDIF, restore outer active state if we are still within RANDOM scope
                        if top.random_val.is_some() {
                            top.is_active = top.outer_active;
                            top.any_matched = false;
                            stack.push(top);
                        }
                    }
                    continue;
                }
                "#ENDRANDOM" => {
                    // Ignored or pop random scope
                    if !stack.is_empty() {
                        stack.pop();
                    }
                    continue;
                }
                _ => {}
            }
        }

        let is_active = stack.last().map(|s| s.is_active).unwrap_or(true);
        if is_active {
            output.push(line);
        }
    }

    output.join("\n")
}
