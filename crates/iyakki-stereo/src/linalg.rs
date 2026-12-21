//! Small dense linear algebra for the calibration and the rectification (3x3 and n x n), f64, no dependency.

pub type V3 = [f64; 3];
pub type M3 = [[f64; 3]; 3];

pub const I3: M3 = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

pub fn mul3(a: &M3, b: &M3) -> M3 {
    let mut o = [[0.0; 3]; 3];
    for i in 0..3 {
        for j in 0..3 {
            o[i][j] = a[i][0] * b[0][j] + a[i][1] * b[1][j] + a[i][2] * b[2][j];
        }
    }
    o
}
pub fn mulv3(a: &M3, v: &V3) -> V3 {
    [dot(&a[0], v), dot(&a[1], v), dot(&a[2], v)]
}
pub fn tr3(a: &M3) -> M3 {
    [[a[0][0], a[1][0], a[2][0]], [a[0][1], a[1][1], a[2][1]], [a[0][2], a[1][2], a[2][2]]]
}
pub fn cross(a: &V3, b: &V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
pub fn dot(a: &V3, b: &V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
pub fn norm(a: &V3) -> f64 {
    dot(a, a).sqrt()
}
/// Rotation matrix of a rotation vector (axis times angle, radians): Rodrigues.
pub fn rot_exp(w: &V3) -> M3 {
    let th = norm(w);
    let k = if th < 1e-12 { [[0.0, -w[2], w[1]], [w[2], 0.0, -w[0]], [-w[1], w[0], 0.0]] } else { skew(&[w[0] / th, w[1] / th, w[2] / th]) };
    if th < 1e-12 {
        return [[1.0 + k[0][0], k[0][1], k[0][2]], [k[1][0], 1.0 + k[1][1], k[1][2]], [k[2][0], k[2][1], 1.0 + k[2][2]]];
    }
    let k2 = mul3(&k, &k);
    let (s, c) = (th.sin(), 1.0 - th.cos());
    let mut o = I3;
    for i in 0..3 {
        for j in 0..3 {
            o[i][j] += s * k[i][j] + c * k2[i][j];
        }
    }
    o
}

fn skew(a: &V3) -> M3 {
    [[0.0, -a[2], a[1]], [a[2], 0.0, -a[0]], [-a[1], a[0], 0.0]]
}

/// Rotation vector of a rotation matrix (angle up to pi).
pub fn rot_log(r: &M3) -> V3 {
    let tr = r[0][0] + r[1][1] + r[2][2];
    let cos = ((tr - 1.0) / 2.0).clamp(-1.0, 1.0);
    let v = [r[2][1] - r[1][2], r[0][2] - r[2][0], r[1][0] - r[0][1]];
    let th = cos.acos();
    let s = th.sin();
    if s > 1e-8 {
        let f = th / (2.0 * s);
        [v[0] * f, v[1] * f, v[2] * f]
    } else if cos > 0.0 {
        [v[0] / 2.0, v[1] / 2.0, v[2] / 2.0]
    } else {
        // a half turn: the axis from the diagonal
        let mut a = [((r[0][0] + 1.0) / 2.0).max(0.0).sqrt(), ((r[1][1] + 1.0) / 2.0).max(0.0).sqrt(), ((r[2][2] + 1.0) / 2.0).max(0.0).sqrt()];
        let big = (0..3).fold(0, |m, i| if a[i] > a[m] { i } else { m });
        for i in 0..3 {
            if i != big && r[big][i] + r[i][big] < 0.0 {
                a[i] = -a[i];
            }
        }
        [a[0] * th, a[1] * th, a[2] * th]
    }
}

/// Eigen decomposition of a symmetric n x n matrix (row-major, destroyed): eigenvalues ascending and the matching unit eigenvectors
/// (`vectors[k]` belongs to `values[k]`). Cyclic Jacobi.
pub fn sym_eigen(a: &mut [f64], n: usize) -> (Vec<f64>, Vec<Vec<f64>>) {
    let mut v = vec![0.0; n * n];
    for i in 0..n {
        v[i * n + i] = 1.0;
    }
    for _sweep in 0..60 {
        let mut off = 0.0;
        for i in 0..n {
            for j in i + 1..n {
                off += a[i * n + j] * a[i * n + j];
            }
        }
        if off < 1e-300 {
            break;
        }
        for p in 0..n {
            for q in p + 1..n {
                let apq = a[p * n + q];
                if apq.abs() < 1e-300 {
                    continue;
                }
                let theta = (a[q * n + q] - a[p * n + p]) / (2.0 * apq);
                let t = theta.signum() / (theta.abs() + (theta * theta + 1.0).sqrt());
                let t = if theta == 0.0 { 1.0 } else { t };
                let c = 1.0 / (t * t + 1.0).sqrt();
                let s = t * c;
                for k in 0..n {
                    let (akp, akq) = (a[k * n + p], a[k * n + q]);
                    a[k * n + p] = c * akp - s * akq;
                    a[k * n + q] = s * akp + c * akq;
                }
                for k in 0..n {
                    let (apk, aqk) = (a[p * n + k], a[q * n + k]);
                    a[p * n + k] = c * apk - s * aqk;
                    a[q * n + k] = s * apk + c * aqk;
                }
                for k in 0..n {
                    let (vkp, vkq) = (v[k * n + p], v[k * n + q]);
                    v[k * n + p] = c * vkp - s * vkq;
                    v[k * n + q] = s * vkp + c * vkq;
                }
            }
        }
    }
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by(|&x, &y| a[x * n + x].total_cmp(&a[y * n + y]));
    let values = order.iter().map(|&k| a[k * n + k]).collect();
    let vectors = order.iter().map(|&k| (0..n).map(|r| v[r * n + k]).collect()).collect();
    (values, vectors)
}

/// Solves `a x = b` (a: n x n row-major) by Gaussian elimination with row pivoting; `None` when singular.
pub fn solve(a: &[f64], b: &[f64], n: usize) -> Option<Vec<f64>> {
    let mut m = a.to_vec();
    let mut x = b.to_vec();
    let scale = a.iter().fold(0.0f64, |s, v| s.max(v.abs())).max(1e-300);
    for c in 0..n {
        let piv = (c..n).max_by(|&i, &j| m[i * n + c].abs().total_cmp(&m[j * n + c].abs()))?;
        if m[piv * n + c].abs() < 1e-13 * scale {
            return None;
        }
        if piv != c {
            for k in 0..n {
                m.swap(c * n + k, piv * n + k);
            }
            x.swap(c, piv);
        }
        for r in c + 1..n {
            let f = m[r * n + c] / m[c * n + c];
            if f != 0.0 {
                for k in c..n {
                    m[r * n + k] -= f * m[c * n + k];
                }
                x[r] -= f * x[c];
            }
        }
    }
    for c in (0..n).rev() {
        let mut v = x[c];
        for k in c + 1..n {
            v -= m[c * n + k] * x[k];
        }
        x[c] = v / m[c * n + c];
    }
    Some(x)
}

/// Levenberg-Marquardt over `params` for `residuals(params)` (numeric Jacobian, Marquardt scaling). Returns the final sum of squares.
pub fn levenberg_marquardt(params: &mut [f64], residuals: &dyn Fn(&[f64]) -> Vec<f64>, iterations: usize) -> f64 {
    let n = params.len();
    let mut r = residuals(params);
    let mut cost: f64 = r.iter().map(|v| v * v).sum();
    let mut lambda = 1e-3;
    let mut p = params.to_vec();
    for _ in 0..iterations {
        let m = r.len();
        let mut jac = vec![0.0; m * n];
        for k in 0..n {
            let h = 1e-6 * (1.0 + p[k].abs());
            let old = p[k];
            p[k] = old + h;
            let rp = residuals(&p);
            p[k] = old - h;
            let rm = residuals(&p);
            p[k] = old;
            for i in 0..m {
                jac[i * n + k] = (rp[i] - rm[i]) / (2.0 * h);
            }
        }
        let mut jtj = vec![0.0; n * n];
        let mut jtr = vec![0.0; n];
        for i in 0..m {
            let row = &jac[i * n..(i + 1) * n];
            for a in 0..n {
                if row[a] == 0.0 {
                    continue;
                }
                jtr[a] += row[a] * r[i];
                for b in a..n {
                    jtj[a * n + b] += row[a] * row[b];
                }
            }
        }
        for a in 0..n {
            for b in 0..a {
                jtj[a * n + b] = jtj[b * n + a];
            }
        }
        let mut improved = false;
        for _ in 0..25 {
            let mut aug = jtj.clone();
            for k in 0..n {
                aug[k * n + k] += lambda * jtj[k * n + k].max(1e-12);
            }
            let neg: Vec<f64> = jtr.iter().map(|v| -v).collect();
            if let Some(delta) = solve(&aug, &neg, n) {
                let trial: Vec<f64> = p.iter().zip(&delta).map(|(a, d)| a + d).collect();
                let rt = residuals(&trial);
                let ct: f64 = rt.iter().map(|v| v * v).sum();
                if ct.is_finite() && ct < cost {
                    let done = (cost - ct) < 1e-14 * cost.max(1e-300);
                    p = trial;
                    r = rt;
                    cost = ct;
                    lambda = (lambda / 4.0).max(1e-15);
                    improved = !done;
                    break;
                }
            }
            lambda *= 5.0;
        }
        if !improved {
            break;
        }
    }
    params.copy_from_slice(&p);
    cost
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: &M3, b: &M3, tol: f64) -> bool {
        (0..3).all(|i| (0..3).all(|j| (a[i][j] - b[i][j]).abs() < tol))
    }

    #[test]
    fn exp_of_zero_is_identity_and_a_quarter_turn_about_z_is_exact() {
        assert!(close(&rot_exp(&[0.0; 3]), &I3, 1e-15));
        let r = rot_exp(&[0.0, 0.0, std::f64::consts::FRAC_PI_2]);
        assert!(close(&r, &[[0.0, -1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]], 1e-12));
    }

    #[test]
    fn log_undoes_exp_and_a_rotation_is_orthonormal() {
        for w in [[0.1, -0.2, 0.3], [1.0, 0.5, -0.7], [0.0, 0.0, 1e-9], [2.0, 0.0, 0.0]] {
            let r = rot_exp(&w);
            assert!(close(&mul3(&r, &tr3(&r)), &I3, 1e-12));
            let back = rot_log(&r);
            for k in 0..3 {
                assert!((back[k] - w[k]).abs() < 1e-8, "{w:?} -> {back:?}");
            }
        }
    }

    #[test]
    fn products_and_cross_follow_the_usual_rules() {
        let a = rot_exp(&[0.3, 0.1, -0.4]);
        assert!(close(&mul3(&a, &I3), &a, 1e-15));
        let v = mulv3(&a, &[1.0, 2.0, 3.0]);
        let back = mulv3(&tr3(&a), &v);
        assert!((back[0] - 1.0).abs() < 1e-12 && (back[2] - 3.0).abs() < 1e-12);
        assert_eq!(cross(&[1.0, 0.0, 0.0], &[0.0, 1.0, 0.0]), [0.0, 0.0, 1.0]);
    }

    #[test]
    fn the_eigenpairs_of_a_symmetric_matrix_satisfy_the_definition() {
        let m = [4.0, 1.0, 0.5, 0.0, 1.0, 3.0, 0.2, 0.1, 0.5, 0.2, 2.0, 0.3, 0.0, 0.1, 0.3, 1.0];
        let mut w = m;
        let (vals, vecs) = sym_eigen(&mut w, 4);
        assert!(vals.windows(2).all(|p| p[0] <= p[1]));
        for (k, v) in vecs.iter().enumerate() {
            assert!((v.iter().map(|x| x * x).sum::<f64>() - 1.0).abs() < 1e-12);
            for i in 0..4 {
                let mv: f64 = (0..4).map(|j| m[i * 4 + j] * v[j]).sum();
                assert!((mv - vals[k] * v[i]).abs() < 1e-10, "pair {k} row {i}");
            }
        }
        assert!((vals.iter().sum::<f64>() - 10.0).abs() < 1e-10); // the trace
    }

    #[test]
    fn a_linear_system_is_solved_and_a_singular_one_is_refused() {
        let a = [2.0, 1.0, -1.0, -3.0, -1.0, 2.0, -2.0, 1.0, 2.0];
        let x = solve(&a, &[8.0, -11.0, -3.0], 3).unwrap();
        for (got, want) in x.iter().zip([2.0, 3.0, -1.0]) {
            assert!((got - want).abs() < 1e-12);
        }
        assert!(solve(&[1.0, 2.0, 2.0, 4.0], &[1.0, 2.0], 2).is_none());
    }

    #[test]
    fn levenberg_marquardt_fits_an_exponential_from_a_poor_start() {
        let xs: Vec<f64> = (0..20).map(|i| i as f64 * 0.1).collect();
        let ys: Vec<f64> = xs.iter().map(|x| 2.5 * (0.8 * x).exp() + 1.0).collect();
        let f = |p: &[f64]| xs.iter().zip(&ys).map(|(x, y)| p[0] * (p[1] * x).exp() + p[2] - y).collect::<Vec<f64>>();
        let mut p = [1.0, 0.1, 0.0];
        let cost = levenberg_marquardt(&mut p, &f, 60);
        assert!(cost < 1e-16, "{cost}");
        assert!((p[0] - 2.5).abs() < 1e-6 && (p[1] - 0.8).abs() < 1e-6 && (p[2] - 1.0).abs() < 1e-6, "{p:?}");
    }
}
