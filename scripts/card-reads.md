# How much each way of copying reads from the card

FrameHarbor reads the card once, however many drives it copies to. Copying to each drive in turn reads it once for every drive, and comparing afterwards reads it again.

Counted with `scripts/card-reads.sh` on FrameHarbor 0.1.0 and macOS 27.3, on December 24, 2026. The card is a disk image with 300 MB on it, not a real card. "1.00 times" means every byte was read once.

| drives | tool | read from the card | read back from each drive |
| --- | --- | --- | --- |
| 1 | frameharbor | 1.00 times | 1.00 times |
| 1 | cp | 1.00 times | 0.00 times |
| 1 | ditto | 1.00 times | 0.00 times |
| 1 | rsync | 1.00 times | 0.00 times |
| 1 | cp, then diff | 2.01 times | 1.00 times |
| 1 | rsync, then rsync -c | 2.00 times | 1.00 times |
| 2 | frameharbor | 1.00 times | 1.00 times |
| 2 | cp | 2.01 times | 0.00 times |
| 2 | ditto | 2.00 times | 0.00 times |
| 2 | rsync | 2.00 times | 0.00 times |
| 2 | cp, then diff | 4.01 times | 1.00 times |
| 2 | rsync, then rsync -c | 4.01 times | 1.00 times |
| 3 | frameharbor | 1.00 times | 1.00 times |
| 3 | cp | 3.01 times | 0.00 times |
| 3 | ditto | 3.01 times | 0.00 times |
| 3 | rsync | 3.01 times | 0.00 times |
| 3 | cp, then diff | 6.02 times | 1.00 times |
| 3 | rsync, then rsync -c | 6.01 times | 1.00 times |

- `cp`, `ditto` and `rsync` don't read the copies back, so a bad copy goes unnoticed.
- `diff -r` and `rsync -c` do, but they read the card a second time to compare.
- `rsync` is the one that comes with macOS.
