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

#[cfg(test)]
mod tests {
    use super::*;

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
