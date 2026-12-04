//! The order the words of a command line came in, for a command whose
//! output follows it.

use alt_args::Parser;

#[derive(Parser)]
#[command(name = "t")]
struct Cli {
    revs: Vec<String>,
    #[arg(long)]
    top: bool,
    #[arg(long, short = 'p')]
    prefix: bool,
    #[arg(long, value_name = "N")]
    short: Option<usize>,
    #[arg(order = true)]
    order: Vec<String>,
}

fn order(line: &str) -> String {
    let cli = Cli::try_parse_from(line.split(' ').map(String::from));
    cli.unwrap_or_else(|e| panic!("{e}")).order.join(" ")
}

#[test]
fn each_value_is_told_in_the_order_of_the_words() {
    assert_eq!(order("t --prefix --top"), "prefix top");
    assert_eq!(order("t --top --prefix"), "top prefix");
    assert_eq!(order("t a --top b c -p"), "revs top revs revs prefix");
    assert_eq!(order("t --short 7 a"), "short revs");
    assert_eq!(order("t a -- --top"), "revs revs");
    assert_eq!(order("t"), "");
    // with no subcommands `help` is no word of its own
    assert_eq!(order("t help --top"), "revs top");
    // the order is beside the values, not in their place
    let cli = Cli::try_parse_from("t a --short 7 b -p".split(' ').map(String::from)).unwrap();
    assert_eq!(cli.revs, ["a", "b"]);
    assert_eq!((cli.top, cli.prefix, cli.short), (false, true, Some(7)));
    // the field is no argument: no word sets it
    assert!(Cli::try_parse_from(["t", "--order"].map(String::from)).is_err());
}

#[test]
fn the_usage_line_is_the_one_help_shows() {
    let usage = alt_args::usage(Cli::command());
    assert_eq!(usage, "Usage: t [OPTIONS] [REVS]...");
    let help = Cli::try_parse_from(["t", "--help"].map(String::from))
        .err()
        .unwrap();
    assert!(help.to_string().contains(&usage), "{help}");
}
