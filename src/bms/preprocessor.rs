// BMS preprocessor for #RANDOM, #SETRANDOM, #IF, #ELSEIF, #ELSE, #ENDIF

use rand::Rng;

pub fn preprocess_bms<R: Rng>(text: &str, rng: &mut R) -> String {
    let mut output = Vec::new();

    // Stack frame for nested #IF / #ELSEIF / #ELSE / #ENDIF blocks
    struct IfState {
        saved_random_len: usize, // random_stack length before this #IF block started
        outer_active: bool,      // Whether enclosing scope was active
        random_val: Option<i64>, // Active random value evaluated by this #IF chain
        any_matched: bool,       // Whether any IF/ELSEIF matched so far in this chain
        is_active: bool,         // Whether current branch is being emitted
    }

    let mut random_stack: Vec<Option<i64>> = Vec::new();
    let mut if_stack: Vec<IfState> = Vec::new();

    for line in text.lines() {
        let trimmed = line.trim_start();

        if trimmed.starts_with('#') {
            let upper = trimmed.to_ascii_uppercase();
            let mut parts = upper.split_whitespace();
            let cmd = parts.next().unwrap_or("");

            match cmd {
                "#RANDOM" => {
                    let outer_active = if_stack.last().map(|s| s.is_active).unwrap_or(true);
                    let val = if outer_active {
                        parts
                            .next()
                            .and_then(|arg| arg.parse::<i64>().ok())
                            .filter(|&n| n >= 1)
                            .map(|n| rng.gen_range(1..=n))
                    } else {
                        None
                    };
                    random_stack.push(val);
                    continue;
                }
                // 난수 대신 정해 둔 값을 쓰는 #RANDOM. 모르는 명령으로 넘기면 뒤따르는 #IF 가 모두 거짓이 되어
                // 갈래 안에만 노트가 있는 채보를 열지 못했다.
                "#SETRANDOM" => {
                    let outer_active = if_stack.last().map(|s| s.is_active).unwrap_or(true);
                    let val = if outer_active {
                        parts.next().and_then(|arg| arg.parse::<i64>().ok())
                    } else {
                        None
                    };
                    random_stack.push(val);
                    continue;
                }
                "#IF" => {
                    let target: Option<i64> = parts.next().and_then(|s| s.parse::<i64>().ok());
                    let outer_active = if_stack.last().map(|s| s.is_active).unwrap_or(true);
                    let curr_rand = random_stack.last().copied().flatten();
                    let matched =
                        outer_active && target.is_some() && curr_rand.is_some() && curr_rand == target;

                    if_stack.push(IfState {
                        saved_random_len: random_stack.len(),
                        outer_active,
                        random_val: curr_rand,
                        any_matched: matched,
                        is_active: matched,
                    });
                    continue;
                }
                "#ELSEIF" => {
                    let target: Option<i64> = parts.next().and_then(|s| s.parse::<i64>().ok());
                    if let Some(top) = if_stack.last_mut() {
                        random_stack.truncate(top.saved_random_len);
                        if top.outer_active
                            && !top.any_matched
                            && target.is_some()
                            && top.random_val == target
                        {
                            top.any_matched = true;
                            top.is_active = true;
                        } else {
                            top.is_active = false;
                        }
                    }
                    continue;
                }
                "#ELSE" => {
                    if let Some(top) = if_stack.last_mut() {
                        random_stack.truncate(top.saved_random_len);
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
                    if let Some(top) = if_stack.pop() {
                        random_stack.truncate(top.saved_random_len);
                    }
                    continue;
                }
                "#ENDRANDOM" => {
                    let min_len = if_stack.last().map(|s| s.saved_random_len).unwrap_or(0);
                    if random_stack.len() > min_len {
                        random_stack.pop();
                    }
                    continue;
                }
                _ => {}
            }
        }

        let is_active = if_stack.last().map(|s| s.is_active).unwrap_or(true);
        if is_active {
            output.push(line);
        }
    }

    output.join("\n")
}
