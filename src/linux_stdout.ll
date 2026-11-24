declare i64 @write(i32, ptr, i64)
declare ptr @__errno_location()

@stdout_error = private unnamed_addr constant [35 x i8] c"IoError: could not write to stdout\0A"

define internal i32 @ax_linux_stdout(ptr %text, i64 %size) {
entry:
  br label %pending

pending:
  %bytes = phi ptr [%text, %entry], [%next, %progress], [%bytes, %interrupted]
  %remaining = phi i64 [%size, %entry], [%left, %progress], [%remaining, %interrupted]
  %finished = icmp eq i64 %remaining, 0
  br i1 %finished, label %done, label %send

send:
  %written = call i64 @write(i32 1, ptr %bytes, i64 %remaining)
  %advanced = icmp sgt i64 %written, 0
  br i1 %advanced, label %progress, label %check_error

progress:
  %next = getelementptr inbounds i8, ptr %bytes, i64 %written
  %left = sub i64 %remaining, %written
  br label %pending

check_error:
  %failed = icmp slt i64 %written, 0
  br i1 %failed, label %status, label %error

status:
  %errno_ptr = call ptr @__errno_location()
  %errno = load i32, ptr %errno_ptr
  switch i32 %errno, label %error [
    i32 4, label %interrupted ; EINTR
    i32 9, label %done        ; EBADF, stdout is closed
  ]

interrupted:
  br label %pending

error:
  call i64 @write(i32 2, ptr @stdout_error, i64 35)
  ret i32 1

done:
  ret i32 0
}

