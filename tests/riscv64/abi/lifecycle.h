/* Constructors and destructors of the unit under test, with and without a
 * priority. Each one reports to the driver, which prints the report. The
 * lower the priority number, the earlier a constructor runs and the later a
 * destructor does. Equal priorities keep the order of definition for the
 * constructors and reverse it for the destructors. */
#ifndef LIFECYCLE_H
#define LIFECYCLE_H

/* Defined in lifecycle_callee.c. */
int lc_ready(void);

/* Defined in lifecycle_driver.c. */
void drv_note(const char *);

#endif
