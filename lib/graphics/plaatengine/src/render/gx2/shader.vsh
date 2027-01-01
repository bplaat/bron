; Transforms world space positions by the view projection matrix, applies the texture coordinate
; transform and passes the lit color and the offset from the camera for pixel fog

; $MODE = "UniformRegister"
; $SPI_VS_OUT_CONFIG.VS_EXPORT_COUNT = 2
; $NUM_SPI_VS_OUT_ID = 1
; $SPI_VS_OUT_ID[0].SEMANTIC_0 = 0
; $SPI_VS_OUT_ID[0].SEMANTIC_1 = 1
; $SPI_VS_OUT_ID[0].SEMANTIC_2 = 2

; C0 to C3, the rows of the view projection matrix
; $UNIFORM_VARS[0].name = "uViewProjection"
; $UNIFORM_VARS[0].type = "mat4"
; $UNIFORM_VARS[0].count = 1
; $UNIFORM_VARS[0].block = -1
; $UNIFORM_VARS[0].offset = 0
; C4, the texture coordinate scale in xy and offset in zw
; $UNIFORM_VARS[1].name = "uUvTransform"
; $UNIFORM_VARS[1].type = "vec4"
; $UNIFORM_VARS[1].count = 1
; $UNIFORM_VARS[1].block = -1
; $UNIFORM_VARS[1].offset = 16
; C5, the camera position
; $UNIFORM_VARS[2].name = "uCamera"
; $UNIFORM_VARS[2].type = "vec4"
; $UNIFORM_VARS[2].count = 1
; $UNIFORM_VARS[2].block = -1
; $UNIFORM_VARS[2].offset = 20

; R1
; $ATTRIB_VARS[0].name = "aPosition"
; $ATTRIB_VARS[0].type = "vec4"
; $ATTRIB_VARS[0].location = 0
; R2
; $ATTRIB_VARS[1].name = "aTexCoord"
; $ATTRIB_VARS[1].type = "vec2"
; $ATTRIB_VARS[1].location = 1
; R3
; $ATTRIB_VARS[2].name = "aColor"
; $ATTRIB_VARS[2].type = "vec4"
; $ATTRIB_VARS[2].location = 2

00 CALL_FS NO_BARRIER
01 ALU:
    0  x: DOT4   R4.x, R1.x, C0.x
       y: DOT4   ____, R1.y, C0.y
       z: DOT4   ____, R1.z, C0.z
       w: DOT4   ____, R1.w, C0.w
    1  x: DOT4   ____, R1.x, C1.x
       y: DOT4   R4.y, R1.y, C1.y
       z: DOT4   ____, R1.z, C1.z
       w: DOT4   ____, R1.w, C1.w
    2  x: DOT4   ____, R1.x, C2.x
       y: DOT4   ____, R1.y, C2.y
       z: DOT4   R4.z, R1.z, C2.z
       w: DOT4   ____, R1.w, C2.w
    3  x: DOT4   ____, R1.x, C3.x
       y: DOT4   ____, R1.y, C3.y
       z: DOT4   ____, R1.z, C3.z
       w: DOT4   R4.w, R1.w, C3.w
    4  x: MULADD R2.x, R2.x, C4.x, C4.z
       y: MULADD R2.y, R2.y, C4.y, C4.w
    5  x: ADD    R5.x, R1.x, -C5.x
       y: ADD    R5.y, R1.y, -C5.y
       z: ADD    R5.z, R1.z, -C5.z
02 EXP_DONE: POS0, R4
03 EXP: PARAM0, R2 NO_BARRIER
04 EXP: PARAM1, R3 NO_BARRIER
05 EXP_DONE: PARAM2, R5.xyz0 NO_BARRIER
END_OF_PROGRAM
