//! Dense matrices, row by row in one vector: small ones, solved a few
//! times when a circuit is compiled or a knob moves.

/// The inverse of a square matrix of `n` rows, by elimination with the
/// largest pivot of each column. `None` when it has none: the row that
/// could not be solved is given, to say which node it was.
pub fn inverse(matrix: &[f64], n: usize) -> Result<Vec<f64>, usize> {
    let mut a = matrix.to_vec();
    let mut inverse = vec![0.0; n * n];
    for i in 0..n {
        inverse[i * n + i] = 1.0;
    }
    // How large each row was, to judge a pivot against.
    let scale: Vec<f64> = (0..n)
        .map(|row| {
            a[row * n..(row + 1) * n]
                .iter()
                .fold(0.0_f64, |m, v| m.max(v.abs()))
        })
        .collect();
    for column in 0..n {
        let mut best = column;
        for row in column + 1..n {
            if a[row * n + column].abs() > a[best * n + column].abs() {
                best = row;
            }
        }
        let pivot = a[best * n + column];
        if pivot.abs() <= 1e-13 * scale[best].max(1e-300) || !pivot.is_finite() {
            return Err(column);
        }
        if best != column {
            for k in 0..n {
                a.swap(best * n + k, column * n + k);
                inverse.swap(best * n + k, column * n + k);
            }
        }
        for k in 0..n {
            a[column * n + k] /= pivot;
            inverse[column * n + k] /= pivot;
        }
        for row in 0..n {
            let factor = a[row * n + column];
            if row == column || factor == 0.0 {
                continue;
            }
            for k in 0..n {
                a[row * n + k] -= factor * a[column * n + k];
                inverse[row * n + k] -= factor * inverse[column * n + k];
            }
        }
    }
    Ok(inverse)
}

/// `a` of `rows` by `inner` times `b` of `inner` by `columns`.
pub fn product(a: &[f64], b: &[f64], rows: usize, inner: usize, columns: usize) -> Vec<f64> {
    let mut out = vec![0.0; rows * columns];
    product_into(&mut out, a, b, rows, inner, columns);
    out
}

/// The same into a vector that is there already: nothing is allocated.
pub fn product_into(
    out: &mut [f64],
    a: &[f64],
    b: &[f64],
    rows: usize,
    inner: usize,
    columns: usize,
) {
    for row in 0..rows {
        for column in 0..columns {
            let mut sum = 0.0;
            for k in 0..inner {
                sum += a[row * inner + k] * b[k * columns + column];
            }
            out[row * columns + column] = sum;
        }
    }
}

/// Solves `a x = b` in place for `b` of `columns` columns, `a` being
/// `n` by `n`; both are overwritten, and `b` holds the answer. False
/// when `a` has no inverse. Nothing is allocated.
pub fn solve_in_place(a: &mut [f64], b: &mut [f64], n: usize, columns: usize) -> bool {
    for column in 0..n {
        let mut best = column;
        for row in column + 1..n {
            if a[row * n + column].abs() > a[best * n + column].abs() {
                best = row;
            }
        }
        let pivot = a[best * n + column];
        if pivot.abs() < 1e-300 || !pivot.is_finite() {
            return false;
        }
        if best != column {
            for k in 0..n {
                a.swap(best * n + k, column * n + k);
            }
            for k in 0..columns {
                b.swap(best * columns + k, column * columns + k);
            }
        }
        for row in column + 1..n {
            let factor = a[row * n + column] / pivot;
            if factor == 0.0 {
                continue;
            }
            for k in column..n {
                a[row * n + k] -= factor * a[column * n + k];
            }
            for k in 0..columns {
                b[row * columns + k] -= factor * b[column * columns + k];
            }
        }
    }
    for column in (0..n).rev() {
        let pivot = a[column * n + column];
        for k in 0..columns {
            let mut sum = b[column * columns + k];
            for other in column + 1..n {
                sum -= a[column * n + other] * b[other * columns + k];
            }
            b[column * columns + k] = sum / pivot;
        }
    }
    true
}

/// The sum of the products of two rows, taken four at a time: a sum
/// kept in one place waits for each addition before the next, and this
/// one does not. The same numbers in the same order every time.
#[inline]
pub fn dot(a: &[f64], b: &[f64]) -> f64 {
    let mut sums = [0.0_f64; 4];
    let (a_four, a_rest) = a.as_chunks::<4>();
    let (b_four, b_rest) = b.as_chunks::<4>();
    for (x, y) in a_four.iter().zip(b_four) {
        sums[0] += x[0] * y[0];
        sums[1] += x[1] * y[1];
        sums[2] += x[2] * y[2];
        sums[3] += x[3] * y[3];
    }
    let mut rest = 0.0;
    for (x, y) in a_rest.iter().zip(b_rest) {
        rest += x * y;
    }
    (sums[0] + sums[1]) + (sums[2] + sums[3]) + rest
}

/// Solves `a x = b` in place for one column `b`, `a` being `n` by `n`:
/// what [`solve_in_place`] does, for the small systems the solver of
/// the devices makes at every step. False when `a` has no inverse.
pub fn solve_one(a: &mut [f64], b: &mut [f64], n: usize) -> bool {
    let (a, b) = (&mut a[..n * n], &mut b[..n]);
    for column in 0..n {
        let mut best = column;
        let mut most = a[column * n + column].abs();
        for row in column + 1..n {
            let here = a[row * n + column].abs();
            if here > most {
                (best, most) = (row, here);
            }
        }
        if most < 1e-300 || !most.is_finite() {
            return false;
        }
        if best != column {
            let (upper, lower) = a.split_at_mut(best * n);
            upper[column * n..(column + 1) * n].swap_with_slice(&mut lower[..n]);
            b.swap(best, column);
        }
        let (upper, lower) = a.split_at_mut((column + 1) * n);
        let pivot_row = &upper[column * n + column..];
        // One division for a pivot, and not one for each row under it.
        let pivot = 1.0 / pivot_row[0];
        let (b_upper, b_lower) = b.split_at_mut(column + 1);
        let b_pivot = b_upper[column];
        for (row, b_row) in lower.chunks_exact_mut(n).zip(b_lower) {
            let row = &mut row[column..];
            let factor = row[0] * pivot;
            if factor == 0.0 {
                continue;
            }
            for (x, y) in row.iter_mut().zip(pivot_row) {
                *x -= factor * y;
            }
            *b_row -= factor * b_pivot;
        }
    }
    for column in (0..n).rev() {
        let row = &a[column * n + column..(column + 1) * n];
        let mut sum = b[column];
        for (x, y) in row[1..].iter().zip(&b[column + 1..]) {
            sum -= x * y;
        }
        b[column] = sum / row[0];
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_small_system_is_solved_as_the_general_one_solves_it() {
        // Rows that have to change places, and ones that do not.
        let a = [0.0, 2.0, 1.0, 1.0, 1.0, 0.0, 3.0, 0.0, -1.0];
        let b = [5.0, 3.0, 2.0];
        let (mut a1, mut b1, mut a2, mut b2) = (a, b, a, b);
        assert!(solve_in_place(&mut a1, &mut b1, 3, 1));
        assert!(solve_one(&mut a2, &mut b2, 3));
        for (x, y) in b1.iter().zip(&b2) {
            assert!((x - y).abs() < 1e-12, "{b1:?} and {b2:?}");
        }
        // 2y + z = 5, x + y = 3, 3x - z = 2: x = 1, y = 2, z = 1.
        assert!((b2[0] - 1.0).abs() < 1e-12 && (b2[1] - 2.0).abs() < 1e-12);
        let mut none = [1.0, 2.0, 2.0, 4.0];
        assert!(!solve_one(&mut none, &mut [1.0, 1.0], 2));
        assert!(solve_one(&mut [], &mut [], 0));
    }

    #[test]
    fn a_matrix_times_its_inverse_is_one() {
        let a = [4.0, 7.0, 2.0, 3.0, 6.0, 1.0, 2.0, 5.0, 3.0];
        let inv = inverse(&a, 3).unwrap();
        let one = product(&a, &inv, 3, 3, 3);
        for row in 0..3 {
            for column in 0..3 {
                let want = f64::from(u8::from(row == column));
                assert!((one[row * 3 + column] - want).abs() < 1e-12, "{one:?}");
            }
        }
        // Solving gives the same as multiplying by the inverse.
        let mut left = a.to_vec();
        let mut right = vec![1.0, 2.0, 3.0];
        assert!(solve_in_place(&mut left, &mut right, 3, 1));
        let by_inverse = product(&inv, &[1.0, 2.0, 3.0], 3, 3, 1);
        for (a, b) in right.iter().zip(&by_inverse) {
            assert!((a - b).abs() < 1e-12);
        }
    }

    #[test]
    fn a_matrix_with_no_inverse_says_which_column() {
        // The third row is the sum of the first two.
        let a = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 5.0, 7.0, 9.0];
        assert_eq!(inverse(&a, 3), Err(2));
        let mut b = vec![1.0, 1.0, 1.0];
        assert!(
            !solve_in_place(&mut a.to_vec(), &mut b, 3, 1)
                || b.iter().any(|v| !v.is_finite() || v.abs() > 1e12)
        );
    }
}
