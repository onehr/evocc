/* The other side of floats.c, compiled by GCC. */
double ext_scale(double x, double k) { return x * k; }

double ext_sum(const double *v, int n)
{
    double s = 0.0;
    for (int i = 0; i < n; i++)
        s += v[i];
    return s;
}

float ext_mix(float a, int i, float b, long l, double d)
{
    return a * (float)i + b + (float)l / 1000.0f + (float)d;
}
