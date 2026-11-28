declare i64 @fwrite(ptr, i64, i64, ptr)
declare i32 @fflush(ptr)
declare i32 @isatty(i32)
declare i64 @write(i32, ptr, i64)
declare ptr @__errno_location()

@stdout = external global ptr
@stdout_terminal = internal global i1 false
@stdout_error = private unnamed_addr constant [35 x i8] c"IoError: could not write to stdout\0A"

define internal void @ax_linux_stdout_init() {
entry:
  %terminal = call i32 @isatty(i32 1)
  %flag = icmp ne i32 %terminal, 0
  store i1 %flag, ptr @stdout_terminal
  ret void
}

define internal i32 @ax_linux_stdout_error() {
entry:
  %errno_ptr = call ptr @__errno_location()
  %errno = load i32, ptr %errno_ptr
  %closed = icmp eq i32 %errno, 9
  br i1 %closed, label %done, label %error

error:
  call i64 @write(i32 2, ptr @stdout_error, i64 35)
  ret i32 1

done:
  ret i32 0
}

define internal i32 @ax_linux_stdout_finish() {
entry:
  %stream = load ptr, ptr @stdout
  %status = call i32 @fflush(ptr %stream)
  %ok = icmp eq i32 %status, 0
  br i1 %ok, label %done, label %error

error:
  %failure = call i32 @ax_linux_stdout_error()
  ret i32 %failure

done:
  ret i32 0
}

define internal i32 @ax_linux_stdout(ptr %text, i64 %size) {
entry:
  %stream = load ptr, ptr @stdout
  %written = call i64 @fwrite(ptr %text, i64 1, i64 %size, ptr %stream)
  %ok = icmp eq i64 %written, %size
  br i1 %ok, label %check_terminal, label %error

check_terminal:
  %terminal = load i1, ptr @stdout_terminal
  br i1 %terminal, label %flush, label %done

flush:
  %status = call i32 @ax_linux_stdout_finish()
  ret i32 %status

error:
  %failure = call i32 @ax_linux_stdout_error()
  ret i32 %failure

done:
  ret i32 0
}
