;;; A Common Lisp sample
#| block #| nested |# comment |#
(defun square (x)
  "Return the square of X."
  (* x x))
(defparameter *limit* 10)
(let ((name #\a) (keys '(:test #'equal)))
  (format t "~a ~d~%" name (square #x1F)))
