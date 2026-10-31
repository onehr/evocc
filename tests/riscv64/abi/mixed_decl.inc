/* Declarations of the functions of mixed_checks.inc under PREFIX. */
#define CAT2(a, b) a##b
#define CAT(a, b) CAT2(a, b)
#define NAME(x) CAT(PREFIX, x)

unsigned long NAME(pairs)(MDL a, MLD b, MFI c, MIF d);
unsigned long NAME(floats)(MFF a, MDD b, MF c, MD d);
unsigned long NAME(hetero)(MFD a, MDF b);
unsigned long NAME(integer)(MFFF a, MDDD b, MARR c, MNEST d, MUN e, MIL f);
unsigned long NAME(small)(MFL a, MLF b, MCF c, MPK d);
unsigned long NAME(pieces)(MBF a, MAL b);
unsigned long NAME(int_full)(long i0, long i1, long i2, long i3, long i4, long i5, long i6, long i7, MDL r, double after);
unsigned long NAME(int_full_ff)(long i0, long i1, long i2, long i3, long i4, long i5, long i6, long i7, MFF r, MFI q);
unsigned long NAME(int_seven)(long i0, long i1, long i2, long i3, long i4, long i5, long i6, MDL r, MIL s);
unsigned long NAME(fp_full)(double d0, double d1, double d2, double d3, double d4, double d5, double d6, double d7, MDL r, MLD s);
unsigned long NAME(fp_seven)(double d0, double d1, double d2, double d3, double d4, double d5, double d6, MDD r, MDL s);
unsigned long NAME(fp_full_single)(double d0, double d1, double d2, double d3, double d4, double d5, double d6, double d7, MF r, MFF s);
MBF NAME(ret_bf)(void);
MAL NAME(ret_al)(void);
MDL NAME(ret_dl)(void);
MLD NAME(ret_ld)(void);
MFI NAME(ret_fi)(void);
MIF NAME(ret_if)(void);
MFF NAME(ret_ff)(void);
MDD NAME(ret_dd)(void);
MF NAME(ret_f)(void);
MD NAME(ret_d)(void);
MFD NAME(ret_fd)(void);
MDF NAME(ret_df)(void);
MFFF NAME(ret_fff)(void);
MDDD NAME(ret_ddd)(void);
MFL NAME(ret_fl)(void);
MLF NAME(ret_lf)(void);
MUN NAME(ret_mun)(void);
MPK NAME(ret_mpk)(void);
MDL NAME(echo_dl)(MDL);
MFD NAME(echo_fd)(MFD);
MDDD NAME(echo_ddd)(MDDD);
