/* The calls of one side: CALLER builds the records and calls CALLEE, which the
 * other compiler wrote. */
#define CAT2(a, b) a##b
#define CAT(a, b) CAT2(a, b)
#define CALLER(x) CAT(CALLER_PREFIX, x)
#define CALLEE(x) CAT(CALLEE_PREFIX, x)

unsigned long CALLER(pairs)(void)
{
    MDL v0 = MK_MDL;
    MLD v1 = MK_MLD;
    MFI v2 = MK_MFI;
    MIF v3 = MK_MIF;
    return CALLEE(pairs)(v0, v1, v2, v3);
}

unsigned long CALLER(floats)(void)
{
    MFF v0 = MK_MFF;
    MDD v1 = MK_MDD;
    MF v2 = MK_MF;
    MD v3 = MK_MD;
    return CALLEE(floats)(v0, v1, v2, v3);
}

unsigned long CALLER(pieces)(void)
{
    MBF v0 = MK_MBF;
    MAL v1 = MK_MAL;
    return CALLEE(pieces)(v0, v1);
}

unsigned long CALLER(ret_bf)(void)
{
    MBF r = CALLEE(ret_bf)();
    return CK_MBF(r, 0);
}

unsigned long CALLER(ret_al)(void)
{
    MAL r = CALLEE(ret_al)();
    return CK_MAL(r, 0);
}

unsigned long CALLER(hetero)(void)
{
    MFD v0 = MK_MFD;
    MDF v1 = MK_MDF;
    return CALLEE(hetero)(v0, v1);
}

unsigned long CALLER(integer)(void)
{
    MFFF v0 = MK_MFFF;
    MDDD v1 = MK_MDDD;
    MARR v2 = MK_MARR;
    MNEST v3 = MK_MNEST;
    MUN v4 = MK_MUN;
    MIL v5 = MK_MIL;
    return CALLEE(integer)(v0, v1, v2, v3, v4, v5);
}

unsigned long CALLER(small)(void)
{
    MFL v0 = MK_MFL;
    MLF v1 = MK_MLF;
    MCF v2 = MK_MCF;
    MPK v3 = MK_MPK;
    return CALLEE(small)(v0, v1, v2, v3);
}

unsigned long CALLER(int_full)(void)
{
    MDL v8 = MK_MDL;
    return CALLEE(int_full)(IL(0), IL(1), IL(2), IL(3), IL(4), IL(5), IL(6), IL(7), v8, 99.5);
}

unsigned long CALLER(int_full_ff)(void)
{
    MFF v8 = MK_MFF;
    MFI v9 = MK_MFI;
    return CALLEE(int_full_ff)(IL(0), IL(1), IL(2), IL(3), IL(4), IL(5), IL(6), IL(7), v8, v9);
}

unsigned long CALLER(int_seven)(void)
{
    MDL v7 = MK_MDL;
    MIL v8 = MK_MIL;
    return CALLEE(int_seven)(IL(0), IL(1), IL(2), IL(3), IL(4), IL(5), IL(6), v7, v8);
}

unsigned long CALLER(fp_full)(void)
{
    MDL v8 = MK_MDL;
    MLD v9 = MK_MLD;
    return CALLEE(fp_full)(DL(0), DL(1), DL(2), DL(3), DL(4), DL(5), DL(6), DL(7), v8, v9);
}

unsigned long CALLER(fp_seven)(void)
{
    MDD v7 = MK_MDD;
    MDL v8 = MK_MDL;
    return CALLEE(fp_seven)(DL(0), DL(1), DL(2), DL(3), DL(4), DL(5), DL(6), v7, v8);
}

unsigned long CALLER(fp_full_single)(void)
{
    MF v8 = MK_MF;
    MFF v9 = MK_MFF;
    return CALLEE(fp_full_single)(DL(0), DL(1), DL(2), DL(3), DL(4), DL(5), DL(6), DL(7), v8, v9);
}

unsigned long CALLER(ret_dl)(void)
{
    MDL r = CALLEE(ret_dl)();
    return CK_MDL(r, 0);
}

unsigned long CALLER(ret_ld)(void)
{
    MLD r = CALLEE(ret_ld)();
    return CK_MLD(r, 0);
}

unsigned long CALLER(ret_fi)(void)
{
    MFI r = CALLEE(ret_fi)();
    return CK_MFI(r, 0);
}

unsigned long CALLER(ret_if)(void)
{
    MIF r = CALLEE(ret_if)();
    return CK_MIF(r, 0);
}

unsigned long CALLER(ret_ff)(void)
{
    MFF r = CALLEE(ret_ff)();
    return CK_MFF(r, 0);
}

unsigned long CALLER(ret_dd)(void)
{
    MDD r = CALLEE(ret_dd)();
    return CK_MDD(r, 0);
}

unsigned long CALLER(ret_f)(void)
{
    MF r = CALLEE(ret_f)();
    return CK_MF(r, 0);
}

unsigned long CALLER(ret_d)(void)
{
    MD r = CALLEE(ret_d)();
    return CK_MD(r, 0);
}

unsigned long CALLER(ret_fd)(void)
{
    MFD r = CALLEE(ret_fd)();
    return CK_MFD(r, 0);
}

unsigned long CALLER(ret_df)(void)
{
    MDF r = CALLEE(ret_df)();
    return CK_MDF(r, 0);
}

unsigned long CALLER(ret_fff)(void)
{
    MFFF r = CALLEE(ret_fff)();
    return CK_MFFF(r, 0);
}

unsigned long CALLER(ret_ddd)(void)
{
    MDDD r = CALLEE(ret_ddd)();
    return CK_MDDD(r, 0);
}

unsigned long CALLER(ret_fl)(void)
{
    MFL r = CALLEE(ret_fl)();
    return CK_MFL(r, 0);
}

unsigned long CALLER(ret_lf)(void)
{
    MLF r = CALLEE(ret_lf)();
    return CK_MLF(r, 0);
}

unsigned long CALLER(ret_mun)(void)
{
    MUN r = CALLEE(ret_mun)();
    return CK_MUN(r, 0);
}

unsigned long CALLER(ret_mpk)(void)
{
    MPK r = CALLEE(ret_mpk)();
    return CK_MPK(r, 0);
}

unsigned long CALLER(echo)(void)
{
    MDL a = MK_MDL;
    MFD b = MK_MFD;
    MDDD c = MK_MDDD;
    MDL a2 = CALLEE(echo_dl)(a);
    MFD b2 = CALLEE(echo_fd)(b);
    MDDD c2 = CALLEE(echo_ddd)(c);
    return CK_MDL(a2, 0) | CK_MFD(b2, 2) | CK_MDDD(c2, 4);
}
