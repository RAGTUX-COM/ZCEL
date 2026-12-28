//! Prints how much heap a cell of each kind costs, and how many
//! allocations of which sizes make that up, by counting what is live
//! after building a column of them. A column of formulas is a filled
//! column, whose copies share one tree. Before that, the most memory that
//! sorting a list beside lookups takes, which must be under 1 GB:
//! `cargo run --release -p zcel_io --example heap_probe`.
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};
use zcel_core::{Book, CellRef, SheetId};

#[path = "../benches/workload.rs"]
mod workload;

struct Counting;
static LIVE: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);
static BY_SIZE: [AtomicUsize; 64] = [const { AtomicUsize::new(0) }; 64];
fn bucket(size: usize) -> usize {
    if size <= 256 {
        size / 8
    } else {
        33 + (size.ilog2() as usize - 8).min(30)
    }
}
#[allow(unsafe_code)]
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        let live = LIVE.fetch_add(l.size(), Ordering::Relaxed) + l.size();
        PEAK.fetch_max(live, Ordering::Relaxed);
        BY_SIZE[bucket(l.size())].fetch_add(1, Ordering::Relaxed);
        unsafe { System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        LIVE.fetch_sub(l.size(), Ordering::Relaxed);
        BY_SIZE[bucket(l.size())].fetch_sub(1, Ordering::Relaxed);
        unsafe { System.dealloc(p, l) }
    }
}
#[global_allocator]
static A: Counting = Counting;

fn probe(name: &str, n: u32, f: impl Fn(u32) -> String) {
    let before = LIVE.load(Ordering::Relaxed);
    let counts: Vec<usize> = BY_SIZE.iter().map(|c| c.load(Ordering::Relaxed)).collect();
    let mut book = Book::new();
    let s = book.first_sheet();
    let edits: Vec<(SheetId, CellRef, String)> =
        (0..n).map(|r| (s, CellRef::new(r, 5), f(r + 1))).collect();
    book.apply(&edits);
    drop(edits);
    let after = LIVE.load(Ordering::Relaxed);
    println!(
        "{name:<28} {:>6.0} bytes per cell",
        (after - before) as f64 / f64::from(n)
    );
    for (i, c) in BY_SIZE.iter().enumerate() {
        let live = c.load(Ordering::Relaxed).saturating_sub(counts[i]);
        if live as u32 >= n / 4 {
            let size = if i <= 32 {
                format!("{}", i * 8)
            } else {
                format!(">={}", 1usize << (i - 33 + 8))
            };
            println!(
                "    {:>8} bytes x {:.2} per cell",
                size,
                live as f64 / f64::from(n)
            );
        }
    }
    println!(
        "    sizes: Expr {} CellValue {} NumberFormat {}",
        size_of::<zcel_core::formula::Expr>(),
        size_of::<zcel_core::CellValue>(),
        size_of::<zcel_core::NumberFormat>()
    );
    drop(book);
}

/// The most memory clearing and sorting a list of 200,000 rows takes
/// beside 20,000 lookups over it, the book itself counted. What reads what
/// must not be written down cell by cell: that was 47 GB.
fn sorted_list() {
    let (mut book, edits) = workload::sorted_list(200_000, 20_000);
    println!("an input takes {} bytes", size_of::<zcel_core::CellInput>());
    let mb = |bytes: usize| bytes >> 20;
    let before = LIVE.load(Ordering::Relaxed);
    PEAK.store(before, Ordering::Relaxed);
    for edit in &edits {
        book.apply(edit);
    }
    let peak = PEAK.load(Ordering::Relaxed);
    println!(
        "a list sorted beside lookups: {} MB, at most {} MB",
        mb(before),
        mb(peak)
    );
    assert!(peak < 1 << 30, "more than a gigabyte");
}

fn main() {
    sorted_list();
    let n = 50_000;
    probe("number", n, |r| format!("{}.25", r));
    probe("short text", n, |r| format!("cat{}", r % 100));
    probe("date", n, |r| format!("2024-01-{:02}", r % 28 + 1));
    probe("=A1*B1-C1", n, |r| format!("=A{r}*B{r}-C{r}"));
    probe("=SUM(A1:D1)", n, |r| format!("=SUM(A{r}:D{r})"));
    probe("=IF(A1>500,\"high\",\"low\")", n, |r| {
        format!("=IF(A{r}>500,\"high\",\"low\")")
    });
    probe("=ROUND(AVERAGE(A1:D1),2)", n, |r| {
        format!("=ROUND(AVERAGE(A{r}:D{r}),2)")
    });
    probe("=VLOOKUP(A1,$H$1:$J$9,3,FALSE)", n, |r| {
        format!("=VLOOKUP(A{r},$H$1:$J$9,3,FALSE)")
    });
    probe("long, seven references", n, |r| {
        format!(
            "=IF(AND(A{r}>0,B{r}<100),ROUND(SUM(A{r}:D{r})*C{r}/MAX(1,E{r}),2),             IFERROR(INDEX($X$1:$X$100,MATCH(A{r},$Y$1:$Y$100,0)),\"none\"))"
        )
    });
    probe("=A1*Rate (a name)", n, |r| format!("=A{r}*Rate"));
    probe("=LET(x,A1,x*2)", n, |r| format!("=LET(x,A{r},x*2)"));
    probe("=LAMBDA(v,v*2)(A1)", n, |r| format!("=LAMBDA(v,v*2)(A{r})"));
    // Each a formula of its own, not a copy of the one above: what a
    // formula costs that shares its tree with nothing.
    probe("=A1*B1-C1, not copies", n, |r| {
        format!("=A{r}*B{r}-C{r}*{r}")
    });
}
