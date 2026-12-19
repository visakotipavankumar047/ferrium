use ferrum_types::SearchMethod;
use std::path::PathBuf;

#[derive(Debug)]
pub enum CliCommand {
    Init,
    Ingest {
        paths: Vec<PathBuf>,
    },
    List,
    Search {
        query: String,
    },
    Ask {
        question: String,
    },
    Rebuild {
        build_hnsw: bool,
    },
    Evaluate {
        dataset: PathBuf,
    },
    Benchmark {
        count: usize,
        dimension: usize,
        seed: u64,
    },
    Help,
}

#[derive(Debug)]
pub struct CliArgs {
    pub workspace: Option<PathBuf>,
    pub collection: Option<String>,
    pub method: Option<SearchMethod>,
    pub top_k: Option<usize>,
    pub json: bool,
    pub command: CliCommand,
}

pub fn parse_args<I>(iter: I) -> Result<CliArgs, String>
where
    I: IntoIterator<Item = String>,
{
    let raw: Vec<String> = iter.into_iter().skip(1).collect();
    if raw.is_empty() || raw[0] == "--help" || raw[0] == "-h" {
        return Ok(CliArgs {
            workspace: None,
            collection: None,
            method: None,
            top_k: None,
            json: false,
            command: CliCommand::Help,
        });
    }

    let sub = raw[0].as_str();
    let mut workspace = None;
    let mut collection = None;
    let mut method = None;
    let mut top_k = None;
    let mut json = false;
    let mut dataset = None;
    let mut count = 1000usize;
    let mut dimension = 1536usize;
    let mut seed = 42u64;
    let mut positionals = Vec::new();

    let mut i = 1;
    while i < raw.len() {
        match raw[i].as_str() {
            "--workspace" => {
                i += 1;
                workspace = Some(PathBuf::from(raw.get(i).ok_or("--workspace requires a path")?));
            }
            "--collection" => {
                i += 1;
                collection = Some(raw.get(i).ok_or("--collection requires a name")?.clone());
            }
            "--method" => {
                i += 1;
                let m = raw.get(i).ok_or("--method requires a value")?;
                method = Some(SearchMethod::from_str_opt(m));
            }
            "--top-k" => {
                i += 1;
                let v = raw.get(i).ok_or("--top-k requires a number")?;
                top_k = Some(v.parse().map_err(|_| "invalid --top-k number")?);
            }
            "--dataset" => {
                i += 1;
                dataset = Some(PathBuf::from(raw.get(i).ok_or("--dataset requires a path")?));
            }
            "--count" => {
                i += 1;
                let v = raw.get(i).ok_or("--count requires a number")?;
                count = v.parse().map_err(|_| "invalid --count")?;
            }
            "--dimension" => {
                i += 1;
                let v = raw.get(i).ok_or("--dimension requires a number")?;
                dimension = v.parse().map_err(|_| "invalid --dimension")?;
            }
            "--seed" => {
                i += 1;
                let v = raw.get(i).ok_or("--seed requires a number")?;
                seed = v.parse().map_err(|_| "invalid --seed")?;
            }
            "--json" => json = true,
            "--help" | "-h" => {
                return Ok(CliArgs {
                    workspace,
                    collection,
                    method,
                    top_k,
                    json,
                    command: CliCommand::Help,
                });
            }
            other if other.starts_with("--") => {
                return Err(format!("unknown flag '{other}'"));
            }
            pos => positionals.push(pos.to_string()),
        }
        i += 1;
    }

    let command = match sub {
        "init" => CliCommand::Init,
        "ingest" => {
            if positionals.is_empty() {
                return Err("ingest requires at least one file path".into());
            }
            CliCommand::Ingest {
                paths: positionals.into_iter().map(PathBuf::from).collect(),
            }
        }
        "list" => CliCommand::List,
        "search" => {
            if positionals.is_empty() {
                return Err("search requires a query string".into());
            }
            CliCommand::Search {
                query: positionals.join(" "),
            }
        }
        "ask" => {
            if positionals.is_empty() {
                return Err("ask requires a question".into());
            }
            CliCommand::Ask {
                question: positionals.join(" "),
            }
        }
        "rebuild" => CliCommand::Rebuild {
            build_hnsw: method != Some(SearchMethod::Exact),
        },
        "evaluate" => CliCommand::Evaluate {
            dataset: dataset.ok_or("evaluate requires --dataset <csv>")?,
        },
        "benchmark" => CliCommand::Benchmark {
            count,
            dimension,
            seed,
        },
        other => return Err(format!("unknown subcommand '{other}'")),
    };

    Ok(CliArgs {
        workspace,
        collection,
        method,
        top_k,
        json,
        command,
    })
}
