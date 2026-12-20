/* Synthetic STM32H573 Secure reset image. Assemble with
 * arm-none-eabi-as -mcpu=cortex-m33 -mthumb partition.S -o partition.o
 * arm-none-eabi-objcopy -O binary -j .text partition.o partition.bin
 * The non-secure application is the USART1 program in stm32h573_board.rs.
 */
.syntax unified
.thumb
.text
    ldr r0, =0x50022000         /* Secure flash register window */
    ldr r1, [r0, #0x88]         /* SECBOOTR_CUR */
    ldr r2, =0x30000000
    str r1, [r2]
    ldr r1, [r0, #0xe0]         /* SECWM1R_CUR */
    str r1, [r2, #4]

    ldr r0, =0x54020c00
    mov r1, #(1 << 14)          /* RCC_APB2ENR.USART1EN */
    str r1, [r0, #0xa4]

    ldr r0, =0x50033000         /* GTZC_MPCBB2 */
    movs r1, #0                 /* first 16 KiB of SRAM2 for the application */
    str r1, [r0, #0x200]        /* PRIVCFGR0 */
    str r1, [r0, #0x100]        /* SECCFGR0 */

    ldr r0, =0xe000edd0         /* SAU CTRL, RNR, RBAR and RLAR */
    str r1, [r0, #8]            /* region 0, flash bank 2 */
    ldr r2, =0x08100000
    str r2, [r0, #12]
    ldr r3, =0x081fffe1
    str r3, [r0, #16]
    movs r1, #1                 /* region 1, application stack */
    str r1, [r0, #8]
    ldr r3, =0x20040000
    str r3, [r0, #12]
    ldr r3, =0x20043fe1
    str r3, [r0, #16]
    movs r1, #2                 /* region 2, USART1 */
    str r1, [r0, #8]
    ldr r3, =0x40013800
    str r3, [r0, #12]
    ldr r3, =0x40013be1
    str r3, [r0, #16]
    movs r1, #1
    str r1, [r0]
    dsb
    isb

    ldr r1, [r2]                /* non-secure vector table */
    msr msp_ns, r1
    ldr r1, [r2, #4]
    bic r1, r1, #1
    bxns r1
    .ltorg
