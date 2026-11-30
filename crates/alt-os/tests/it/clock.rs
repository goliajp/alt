use alt_os::clock::thread_cpu;
use std::time::{Duration, Instant};

fn work(span: Duration) -> u64 {
    let begun = Instant::now();
    let mut sum = 0u64;
    while begun.elapsed() < span {
        for n in 0..10_000u64 {
            sum = std::hint::black_box(sum.wrapping_mul(31).wrapping_add(n));
        }
    }
    sum
}

fn a_thread_is_counted_the_time_it_works_and_not_the_time_it_sleeps() {
    let begun = thread_cpu();
    std::thread::sleep(Duration::from_millis(300));
    let slept = thread_cpu() - begun;
    assert!(slept < Duration::from_millis(100), "{slept:?}");

    let begun = thread_cpu();
    work(Duration::from_millis(400));
    let worked = thread_cpu() - begun;
    // a thread that is kept off its processor works less than the clock
    // says, never more
    assert!(worked > Duration::from_millis(40), "{worked:?}");
    assert!(worked < Duration::from_millis(600), "{worked:?}");
}

fn the_time_of_a_thread_is_its_own() {
    let begun = thread_cpu();
    std::thread::spawn(|| work(Duration::from_millis(300)))
        .join()
        .unwrap();
    let waited = thread_cpu() - begun;
    assert!(waited < Duration::from_millis(100), "{waited:?}");
}

tests![
    a_thread_is_counted_the_time_it_works_and_not_the_time_it_sleeps,
    the_time_of_a_thread_is_its_own,
];
