/* A normal exit with status 133 must not read as the ebreak signal. */
int main(void)
{
    return 133;
}
