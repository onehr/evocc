/* The functions under test, defined under PREFIX. */
#define CAT2(a, b) a##b
#define CAT(a, b) CAT2(a, b)
#define NAME(x) CAT(PREFIX, x)

unsigned long NAME(pairs)(MDL a, MLD b, MFI c, MIF d)
{
    return CK_MDL(a, 0) | CK_MLD(b, 2) | CK_MFI(c, 4) | CK_MIF(d, 6);
}

unsigned long NAME(floats)(MFF a, MDD b, MF c, MD d)
{
    return CK_MFF(a, 0) | CK_MDD(b, 2) | CK_MF(c, 4) | CK_MD(d, 5);
}

unsigned long NAME(hetero)(MFD a, MDF b)
{
    return CK_MFD(a, 0) | CK_MDF(b, 2);
}

unsigned long NAME(integer)(MFFF a, MDDD b, MARR c, MNEST d, MUN e, MIL f)
{
    return CK_MFFF(a, 0) | CK_MDDD(b, 3) | CK_MARR(c, 6) | CK_MNEST(d, 8) | CK_MUN(e, 10) | CK_MIL(f, 11);
}

unsigned long NAME(small)(MFL a, MLF b, MCF c, MPK d)
{
    return CK_MFL(a, 0) | CK_MLF(b, 2) | CK_MCF(c, 4) | CK_MPK(d, 6);
}

unsigned long NAME(pieces)(MBF a, MAL b)
{
    return CK_MBF(a, 0) | CK_MAL(b, 2);
}

unsigned long NAME(int_full)(long i0, long i1, long i2, long i3, long i4, long i5, long i6, long i7, MDL r, double after)
{
    return CKI8(i0, i1, i2, i3, i4, i5, i6, i7) | CK_MDL(r, 8) | DIFF(after, 99.5, 10);
}

unsigned long NAME(int_full_ff)(long i0, long i1, long i2, long i3, long i4, long i5, long i6, long i7, MFF r, MFI q)
{
    return CKI8(i0, i1, i2, i3, i4, i5, i6, i7) | CK_MFF(r, 8) | CK_MFI(q, 10);
}

unsigned long NAME(int_seven)(long i0, long i1, long i2, long i3, long i4, long i5, long i6, MDL r, MIL s)
{
    return CKI7(i0, i1, i2, i3, i4, i5, i6) | CK_MDL(r, 7) | CK_MIL(s, 9);
}

unsigned long NAME(fp_full)(double d0, double d1, double d2, double d3, double d4, double d5, double d6, double d7, MDL r, MLD s)
{
    return CKD8(d0, d1, d2, d3, d4, d5, d6, d7) | CK_MDL(r, 8) | CK_MLD(s, 10);
}

unsigned long NAME(fp_seven)(double d0, double d1, double d2, double d3, double d4, double d5, double d6, MDD r, MDL s)
{
    return CKD7(d0, d1, d2, d3, d4, d5, d6) | CK_MDD(r, 7) | CK_MDL(s, 9);
}

unsigned long NAME(fp_full_single)(double d0, double d1, double d2, double d3, double d4, double d5, double d6, double d7, MF r, MFF s)
{
    return CKD8(d0, d1, d2, d3, d4, d5, d6, d7) | CK_MF(r, 8) | CK_MFF(s, 9);
}

MBF NAME(ret_bf)(void)
{
    MBF r = MK_MBF;
    return r;
}

MAL NAME(ret_al)(void)
{
    MAL r = MK_MAL;
    return r;
}

MDL NAME(ret_dl)(void)
{
    MDL r = MK_MDL;
    return r;
}

MLD NAME(ret_ld)(void)
{
    MLD r = MK_MLD;
    return r;
}

MFI NAME(ret_fi)(void)
{
    MFI r = MK_MFI;
    return r;
}

MIF NAME(ret_if)(void)
{
    MIF r = MK_MIF;
    return r;
}

MFF NAME(ret_ff)(void)
{
    MFF r = MK_MFF;
    return r;
}

MDD NAME(ret_dd)(void)
{
    MDD r = MK_MDD;
    return r;
}

MF NAME(ret_f)(void)
{
    MF r = MK_MF;
    return r;
}

MD NAME(ret_d)(void)
{
    MD r = MK_MD;
    return r;
}

MFD NAME(ret_fd)(void)
{
    MFD r = MK_MFD;
    return r;
}

MDF NAME(ret_df)(void)
{
    MDF r = MK_MDF;
    return r;
}

MFFF NAME(ret_fff)(void)
{
    MFFF r = MK_MFFF;
    return r;
}

MDDD NAME(ret_ddd)(void)
{
    MDDD r = MK_MDDD;
    return r;
}

MFL NAME(ret_fl)(void)
{
    MFL r = MK_MFL;
    return r;
}

MLF NAME(ret_lf)(void)
{
    MLF r = MK_MLF;
    return r;
}

MUN NAME(ret_mun)(void)
{
    MUN r = MK_MUN;
    return r;
}

MPK NAME(ret_mpk)(void)
{
    MPK r = MK_MPK;
    return r;
}

/* A record that goes in and comes back out. */
MDL NAME(echo_dl)(MDL r) { return r; }
MFD NAME(echo_fd)(MFD r) { return r; }
MDDD NAME(echo_ddd)(MDDD r) { return r; }
